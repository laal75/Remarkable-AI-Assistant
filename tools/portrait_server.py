#!/usr/bin/env python3
"""Portrait server for ghostwriter's D&D mode.

Makes a portrait of a character with SDXL-Turbo on this PC's GPU and turns it into the tablet's
inks: black outlines and hatched colour (or black lines only, with "colour": false) on a
transparent background, for the tablet to draw with the pen on a page of its own.

    POST /portrait   {"name": "Aldric", "look": "human paladin, ...", "colour": true}  ->  image/png
    GET  /health                                                                        ->  "ok"

startup.sh starts it; by hand, run it with the Python that has torch, and diffusers on PYTHONPATH:

    PYTHONPATH=<AI-Assistant>/python-libs <python with torch> tools/portrait_server.py
"""

import argparse
import base64
import io
import json
import logging
import os
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import cv2
import numpy as np
import torch
from PIL import Image

from companion import Companions, as_json

# The style goes first: the text encoder reads only the first 77 tokens
LINE_STYLE = (
    "black and white ink line art, coloring book page, clean bold outlines, no shading, "
    "white background, fantasy character portrait, upper body, whole head in view: {look}"
)
COLOUR_STYLE = (
    "comic book illustration, bold black outlines, flat bright colors, cel shading, "
    "white background, fantasy character portrait, upper body, whole head in view: {look}"
)
# For the companion PDF: a full-colour painting, not ink
PAINTED_STYLE = (
    "detailed fantasy character portrait, digital painting, rich colors, dramatic lighting, "
    "upper body, whole head in view, plain background: {look}"
)
# How far a redrawing may stray from someone's first portrait (0: not at all, 1: drawn anew).
# SDXL-Turbo takes whole steps: 0.8 is 3 of its 4, enough for a new setting and a turned pose,
# while the face, hair, armour and colours stay the first portrait's
REDRAW_STRENGTH = 0.8

# IP-Adapter, to draw someone again in a new pose with the face and gear of their first portrait
IP_ADAPTER_WEIGHTS = "ip-adapter-plus_sdxl_vit-h.safetensors"
# 0.4 keeps their face, hair, armour and colours, and leaves room for a new pose and place
IP_ADAPTER_SCALE = 0.4

# The most words of a description used, so that the style is never crowded out
MOST_WORDS = 30

# A portrait as drawn on the tablet: square, this many pixels a side
SIZE = 768
# Ink blobs smaller than this many pixels are specks, not lines
LEAST_SPECK = 40
# More of the picture inked than this takes too long to draw: thinner lines are made instead
MOST_INK = 0.22

# The tablet's coloured inks, as ghostwriter takes them, and the hues drawn in each (OpenCV's
# hue runs 0 to 180): yellow only for true yellows, so that grass and leaves come out green
INK_HUES = [
    ((0, 22), (255, 0, 0)),
    ((22, 34), (255, 255, 0)),
    ((34, 82), (0, 255, 0)),
    ((82, 100), (0, 255, 255)),
    ((100, 135), (0, 0, 255)),
    ((135, 165), (255, 0, 255)),
    ((165, 181), (255, 0, 0)),
]
GREY_INK = (128, 128, 128)

log = logging.getLogger("portrait")

# The AI-Assistant folder, which this ghostwriter folder is in: the model, the data and rmapi are there
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


class Painter:
    """A picture model, loaded the first time it is needed and kept on the GPU until unused for a while."""

    def __init__(self, model_dir, steps, idle_minutes, name):
        self.model_dir = os.path.expanduser(model_dir)
        self.steps = steps
        self.name = name
        self.pipe = None
        self.lock = threading.Lock()
        self.last_used = time.time()
        if idle_minutes > 0:
            threading.Thread(target=self._unload_when_idle, args=(idle_minutes * 60,), daemon=True).start()

    def _unload_when_idle(self, idle_seconds):
        """Give the GPU's memory back when no picture has been asked for in a while."""
        while True:
            time.sleep(60)
            with self.lock:
                if self.pipe is not None and time.time() - self.last_used > idle_seconds:
                    self.pipe = None
                    torch.cuda.empty_cache()
                    log.info("Unloaded %s after %d idle minutes", self.name, idle_seconds // 60)

    def _load(self):
        from diffusers import AutoPipelineForText2Image

        started = time.time()
        pipe = AutoPipelineForText2Image.from_pretrained(self.model_dir, torch_dtype=torch.float16, variant="fp16")
        pipe.to("cuda")
        # SDXL's VAE gives black pictures in half precision: decode in full
        if "XL" in type(pipe).__name__:
            pipe.vae.to(torch.float32)
            pipe.vae.config.force_upcast = False
        self.pipe = pipe
        log.info("Loaded %s from %s in %.1fs", self.name, self.model_dir, time.time() - started)

    def paint(self, prompt, seed=None, width=512, height=512):
        with self.lock:
            self.last_used = time.time()
            if self.pipe is None:
                self._load()
            generator = torch.Generator("cuda").manual_seed(seed if seed is not None else int(time.time()))
            latents = self.pipe(
                prompt=prompt,
                num_inference_steps=self.steps,
                guidance_scale=0.0,
                width=width,
                height=height,
                generator=generator,
                output_type="latent",
            ).images
            return self._decode(latents)

    def paint_like(self, prompt, reference, strength=0.55, seed=None):
        """A picture painted over `reference` (a PIL image): its face, colours and layout kept,
        as much as `strength` (0 to 1) lets the prompt change them. The size of the reference,
        in steps of 64 (768 x 1024 for a portrait)."""
        from diffusers import AutoPipelineForImage2Image

        with self.lock:
            self.last_used = time.time()
            if self.pipe is None:
                self._load()
            pipe = AutoPipelineForImage2Image.from_pipe(self.pipe)
            generator = torch.Generator("cuda").manual_seed(seed if seed is not None else int(time.time()))
            width, height = (reference.width // 64) * 64, (reference.height // 64) * 64
            start = np.array(reference.convert("RGB").resize((width, height), Image.LANCZOS)).astype(np.float32) / 127.5 - 1
            vae = self.pipe.vae
            # Into latents here, with the VAE in its own precision (full, for SDXL), and given to the
            # pipeline as they are: it would otherwise feed the VAE half precision
            with torch.no_grad():
                pixels = torch.from_numpy(start).permute(2, 0, 1)[None].to("cuda", vae.dtype)
                latents = vae.encode(pixels).latent_dist.sample(generator) * vae.config.scaling_factor
            latents = latents.to(self.pipe.unet.dtype)
            # The steps taken are steps x strength: at least one
            steps = max(self.steps, int(np.ceil(1 / strength)))
            latents = pipe(
                prompt=prompt,
                image=latents,
                num_inference_steps=steps,
                strength=strength,
                guidance_scale=0.0,
                generator=generator,
                output_type="latent",
            ).images
            return self._decode(latents)

    def paint_as(self, prompt, reference, ip_adapter_dir, scale=IP_ADAPTER_SCALE, seed=None, width=768, height=1024):
        """A new picture of whoever is in `reference` (a PIL image), as `prompt` says: drawn anew,
        in a new pose or place, with IP-Adapter (h94/IP-Adapter, SDXL plus) giving them the
        reference's face, hair, clothes and colours, as much as `scale` (0 to 1) says."""
        with self.lock:
            self.last_used = time.time()
            if self.pipe is None:
                self._load()
            generator = torch.Generator("cuda").manual_seed(seed if seed is not None else int(time.time()))
            # Loaded for this picture only: with it loaded, every picture must have a reference
            self.pipe.load_ip_adapter(
                ip_adapter_dir,
                subfolder="sdxl_models",
                weight_name=IP_ADAPTER_WEIGHTS,
                image_encoder_folder="models/image_encoder",
            )
            try:
                self.pipe.set_ip_adapter_scale(scale)
                latents = self.pipe(
                    prompt=prompt,
                    ip_adapter_image=reference.convert("RGB"),
                    num_inference_steps=self.steps,
                    guidance_scale=0.0,
                    width=width,
                    height=height,
                    generator=generator,
                    output_type="latent",
                ).images
            finally:
                self.pipe.unload_ip_adapter()
            return self._decode(latents)

    def _decode(self, latents):
        with torch.no_grad():
            latents = latents.to(self.pipe.vae.dtype) / self.pipe.vae.config.scaling_factor
            decoded = self.pipe.vae.decode(latents).sample
        decoded = (decoded / 2 + 0.5).clamp(0, 1)[0].permute(1, 2, 0).float().cpu().numpy()
        return Image.fromarray((decoded * 255).round().astype(np.uint8))


def stable_seed(*parts):
    """A seed that is always the same for the same notebook and name"""
    import zlib

    return zlib.crc32("/".join(parts).lower().encode())


def described(style, words):
    """A prompt: the style, then at most MOST_WORDS of the description"""
    return style.format(look=words)


def few_words(text, fallback):
    return " ".join(text.replace("\n", " ").split()[:MOST_WORDS]) or fallback


def without_specks(mask):
    count, labels, stats, _ = cv2.connectedComponentsWithStats(mask.astype(np.uint8) * 255, connectivity=8)
    keep = stats[:, cv2.CC_STAT_AREA] >= LEAST_SPECK
    keep[0] = False
    return keep[labels]


def dark_lines(grey):
    """The darkest lines of a picture, darker than a threshold, lowered until they are not too much to draw"""
    lines = None
    for threshold in (70, 60, 50, 40):
        lines = without_specks(grey < threshold)
        share = float(lines.mean())
        log.info("Lines darker than %d: %.1f%% inked", threshold, share * 100)
        if share <= MOST_INK:
            break
    return lines


def hatched(shape, spacing, thickness, flip=False):
    """Diagonal lines over a picture of `shape`, `spacing` pixels apart and `thickness` wide"""
    ys, xs = np.indices(shape)
    across = (xs - ys) if flip else (xs + ys)
    return (across % spacing) < thickness


def as_png(rgba):
    out = io.BytesIO()
    Image.fromarray(rgba, "RGBA").save(out, "PNG", optimize=True)
    return out.getvalue()


def in_inks(picture, size, lines=True, spacing=5, thickness=2, grey_shading=True):
    """The picture in the tablet's inks, on transparent: its dark lines in black (if `lines`), and its
    colours as diagonal hatching in the nearest coloured ink, like coloured pencil, so that they do
    not take long to draw. Pale parts, and skin, are left as bare paper. As RGBA pixels."""
    width, height = size
    rgb = cv2.resize(np.array(picture.convert("RGB")), (width, height), interpolation=cv2.INTER_AREA)
    hsv = cv2.cvtColor(rgb, cv2.COLOR_RGB2HSV)
    hue, saturation, value = hsv[..., 0].astype(int), hsv[..., 1].astype(int), hsv[..., 2].astype(int)
    grey = cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY)

    rgba = np.zeros((height, width, 4), dtype=np.uint8)
    black = dark_lines(grey) if lines else np.zeros((height, width), dtype=bool)

    hatch = hatched((height, width), spacing, thickness)
    coloured = (saturation >= 90) & (value >= 70) & ~black
    for (low, high), colour in INK_HUES:
        where = without_specks(coloured & (hue >= low) & (hue < high)) & hatch
        rgba[where] = (*colour, 255)

    if grey_shading:
        shade = (saturation < 90) & (value < 140) & ~black
        if not lines:
            shade = shade | (value < 70)
        where = without_specks(shade) & hatched((height, width), spacing + 2, thickness, flip=True)
        rgba[where & (rgba[..., 3] == 0)] = (*GREY_INK, 255)

    rgba[black] = (0, 0, 0, 255)
    share = float((rgba[..., 3] > 0).mean())
    log.info("In the tablet's inks: %.1f%% inked", share * 100)
    return rgba


def line_art(picture):
    """The picture's dark lines, black on transparent, SIZE pixels square: as a PNG."""
    grey = cv2.cvtColor(np.array(picture.convert("RGB")), cv2.COLOR_RGB2GRAY)
    grey = cv2.resize(grey, (SIZE, SIZE), interpolation=cv2.INTER_CUBIC)
    rgba = np.zeros((SIZE, SIZE, 4), dtype=np.uint8)
    rgba[dark_lines(grey)] = (0, 0, 0, 255)
    return as_png(rgba)


def make_handler(portraits, companions, keep_dir, ip_adapter_dir=None):
    def keep(name, picture, png):
        if keep_dir:
            stamp = time.strftime("%Y%m%d-%H%M%S")
            safe = "".join(c if c.isalnum() else "_" for c in name) or "picture"
            picture.save(os.path.join(keep_dir, f"{stamp}-{safe}.png"))
            with open(os.path.join(keep_dir, f"{stamp}-{safe}-inks.png"), "wb") as f:
                f.write(png)

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):
            log.info("%s %s", self.address_string(), format % args)

        def _send(self, status, body, kind):
            self.send_response(status)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if self.path == "/health":
                self._send(200, b"ok", "text/plain")
            else:
                self._send(404, b"not found", "text/plain")

        def do_POST(self):
            try:
                length = min(int(self.headers.get("Content-Length", "0")), 32 * 1024 * 1024)
                request = json.loads(self.rfile.read(length) or b"{}")
                seed = request.get("seed")
                seed = int(seed) if seed is not None else None
                started = time.time()
                if self.path == "/portrait":
                    name = str(request.get("name", ""))[:80]
                    look = few_words(str(request.get("look", ""))[:600], "a fantasy adventurer")
                    colour = bool(request.get("colour", True))
                    picture = portraits.paint(described(COLOUR_STYLE if colour else LINE_STYLE, look), seed)
                    png = as_png(in_inks(picture, (SIZE, SIZE))) if colour else line_art(picture)
                    log.info("Portrait of %r in %.1fs: %s", name, time.time() - started, look)
                    keep(name, picture, png)
                elif self.path == "/companion/portrait":
                    # A full-colour portrait, as a page of the notebook's companion PDF
                    name = str(request.get("name", ""))[:80]
                    notebook_id = str(request.get("notebook_id", ""))
                    look = str(request.get("look", ""))[:600]
                    # Someone drawn before is drawn like their first portrait: over it, with their
                    # first description first and the same seed, so that they look the same
                    reference = companions.reference(notebook_id, name)
                    if reference:
                        first_look, first_seed, first_picture = reference
                        # What is new first, where the model heeds it most; who they are after it
                        prompt = described(PAINTED_STYLE, few_words(f"{look}, {first_look}" if look else first_look, "a fantasy adventurer"))
                        picture = None
                        if ip_adapter_dir and os.path.exists(os.path.join(ip_adapter_dir, "sdxl_models", IP_ADAPTER_WEIGHTS)):
                            try:
                                picture = portraits.paint_as(prompt, first_picture, ip_adapter_dir, seed=first_seed)
                                log.info("Drawn anew as the first portrait of %r (IP-Adapter)", name)
                            except Exception:
                                log.exception("IP-Adapter failed; painting over the first portrait instead")
                        if picture is None:
                            picture = portraits.paint_like(prompt, first_picture, REDRAW_STRENGTH, first_seed)
                            log.info("Painted over the first portrait of %r", name)
                    else:
                        look = few_words(look, "a fantasy adventurer")
                        first_seed = seed if seed is not None else stable_seed(notebook_id, name)
                        picture = portraits.paint(described(PAINTED_STYLE, look), first_seed, 768, 1024)
                        companions.keep_reference(notebook_id, name, look, first_seed, picture)
                    keep(name, picture, as_png(np.array(picture.convert("RGBA"))))
                    caption = str(request.get("caption", ""))[:600]
                    result = companions.add_page(str(request.get("notebook_id", "")), str(request.get("notebook", "")), name, caption, picture, request.get("folder"))
                    log.info("Companion portrait of %r in %.1fs: %s", name, time.time() - started, result)
                    self._send(200, as_json(result), "application/json")
                    return
                elif self.path == "/companion/page":
                    # A picture made on the tablet (a map), as a page of the companion PDF
                    picture = Image.open(io.BytesIO(base64.b64decode(request.get("png", "")))).convert("RGBA")
                    flat = Image.new("RGB", picture.size, "white")
                    flat.paste(picture, mask=picture.split()[3])
                    # Without the empty margins round it
                    box = Image.eval(flat.convert("L"), lambda value: 255 - value).getbbox()
                    if box:
                        pad = 24
                        flat = flat.crop((max(0, box[0] - pad), max(0, box[1] - pad), min(flat.width, box[2] + pad), min(flat.height, box[3] + pad)))
                    result = companions.add_page(
                        str(request.get("notebook_id", "")),
                        str(request.get("notebook", "")),
                        str(request.get("title", ""))[:80],
                        str(request.get("caption", ""))[:600],
                        flat,
                        request.get("folder"),
                    )
                    log.info("Companion page in %.1fs: %s", time.time() - started, result)
                    self._send(200, as_json(result), "application/json")
                    return
                else:
                    self._send(404, b"not found", "text/plain")
                    return
                self._send(200, png, "image/png")
            except Exception as e:  # the tablet is told, and the server goes on
                log.exception("Could not make a picture")
                self._send(500, str(e).encode(), "text/plain")

    return Handler


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--model", default=os.path.join(ROOT, "models", "sdxl-turbo"), help="the model portraits are made with")
    parser.add_argument("--host", default="0.0.0.0")
    parser.add_argument("--port", type=int, default=7861)
    parser.add_argument("--steps", type=int, default=4)
    parser.add_argument("--idle-minutes", type=int, default=30, help="unload a model after this long unused (0: never)")
    parser.add_argument("--keep", default=os.path.join(ROOT, "data", "portraits"), help="where each picture made is kept ('' for nowhere)")
    parser.add_argument("--ip-adapter", default=os.path.join(ROOT, "models", "ip-adapter"), help="the IP-Adapter folder (h94/IP-Adapter layout), to redraw someone like their first portrait")
    parser.add_argument("--companion-dir", default=os.path.join(ROOT, "data", "companion"), help="where the companion PDFs are kept")
    parser.add_argument("--rmapi", default=os.environ.get("RMAPI", os.path.join(ROOT, "bin", "rmapi")), help="the rmapi program, to send them to the cloud")
    parser.add_argument("--remote-folder", default="", help="the folder in the reMarkable library they go in ('' for the top)")
    parser.add_argument("--test", metavar="LOOK", help="make one colour portrait of LOOK, save it in --keep, and stop")
    args = parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")

    keep_dir = os.path.expanduser(args.keep) if args.keep else None
    if keep_dir:
        os.makedirs(keep_dir, exist_ok=True)
    portraits = Painter(args.model, args.steps, args.idle_minutes, "the portrait model")
    companions = Companions(args.companion_dir, args.rmapi, args.remote_folder)

    if args.test:
        started = time.time()
        picture = portraits.paint(described(COLOUR_STYLE, few_words(args.test, "")), 1)
        rgba = in_inks(picture, (SIZE, SIZE))
        picture.save(os.path.join(keep_dir, "test.png"))
        with open(os.path.join(keep_dir, "test-inks.png"), "wb") as f:
            f.write(as_png(rgba))
        log.info("Test picture in %.1fs, saved in %s", time.time() - started, keep_dir)
        return

    server = ThreadingHTTPServer((args.host, args.port), make_handler(portraits, companions, keep_dir, os.path.expanduser(args.ip_adapter)))
    log.info("Portrait server listening on %s:%d", args.host, args.port)
    server.serve_forever()


if __name__ == "__main__":
    main()
