"""The companion PDF of a notebook (or, in a game, of a campaign: a folder of notebooks): its maps and
portraits in full colour, a page each.

Kept on this PC under <AI-Assistant>/data/companion/<notebook id>/, and sent to the reMarkable cloud
with rmapi (github.com/ddvk/rmapi) after each new page, to sync down to the tablet as a document
of its own, "<notebook name> - Maps and Portraits", beside the notebook.
"""

import glob
import json
import logging
import os
import shutil
import subprocess
import textwrap
import threading
import time

from PIL import Image, ImageDraw, ImageFont

log = logging.getLogger("companion")

# A page the shape of the Paper Pro's screen
PAGE = (1620, 2160)
# The pictures in the PDF: smaller, so that the tablet needs less memory to show them
PDF_PAGE = (1080, 1440)
MARGIN = 90
TITLE_SIZE = 72
CAPTION_SIZE = 44


def font(size, bold=False):
    names = ["DejaVuSans-Bold.ttf", "LiberationSans-Bold.ttf"] if bold else ["DejaVuSans.ttf", "LiberationSans-Regular.ttf"]
    for name in names:
        found = glob.glob(f"/usr/share/fonts/**/{name}", recursive=True)
        if found:
            return ImageFont.truetype(found[0], size)
    return ImageFont.load_default()


class Companions:
    def __init__(self, folder, rmapi, remote_folder):
        self.folder = os.path.expanduser(folder)
        self.rmapi = rmapi
        self.remote_folder = remote_folder
        self.lock = threading.Lock()

    def _dir(self, notebook_id):
        safe = "".join(c for c in notebook_id if c.isalnum() or c == "-") or "notebook"
        return os.path.join(self.folder, safe)

    def _reference_files(self, notebook_id, name):
        safe = "".join(c if c.isalnum() else "_" for c in name.strip().lower()) or "someone"
        folder = os.path.join(self._dir(notebook_id), "characters")
        return folder, os.path.join(folder, f"{safe}.png"), os.path.join(folder, f"{safe}.json")

    def reference(self, notebook_id, name):
        """Someone's first portrait in this notebook, to draw them like it again: how they were
        described, its seed, and the picture (PIL). None if they have not been drawn."""
        _, picture_path, about_path = self._reference_files(notebook_id, name)
        if not (os.path.exists(picture_path) and os.path.exists(about_path)):
            return None
        with open(about_path) as f:
            about = json.load(f)
        return about.get("look", ""), int(about.get("seed", 0)), Image.open(picture_path).convert("RGB")

    def keep_reference(self, notebook_id, name, look, seed, picture):
        """Keep someone's first portrait, for later ones to be drawn like it"""
        folder, picture_path, about_path = self._reference_files(notebook_id, name)
        os.makedirs(folder, exist_ok=True)
        picture.save(picture_path)
        with open(about_path, "w") as f:
            json.dump({"name": name, "look": look, "seed": seed}, f)
        log.info("Kept the first portrait of %r, to draw them like it again", name)

    def add_page(self, notebook_id, notebook_name, title, caption, picture, folder=None):
        """Add a page with `picture` (a PIL image) on it, titled and captioned, to the notebook's
        companion PDF, and send it to the cloud. What became of it, as a dict."""
        with self.lock:
            here = self._dir(notebook_id)
            os.makedirs(os.path.join(here, "pages"), exist_ok=True)
            # Named once, when it is first made, and kept by that name: renaming the notebook (or
            # the campaign's folder) must not make another
            name_file = os.path.join(here, "name.txt")
            try:
                with open(name_file) as f:
                    name = f.read().strip()
            except OSError:
                name = ""
            if not name:
                name = f"{(notebook_name or 'Notebook').strip()} - Maps and Portraits"
                with open(name_file, "w") as f:
                    f.write(name)
            pages = sorted(glob.glob(os.path.join(here, "pages", "*.png")))
            number = len(pages) + 1
            page = self._page(title, caption, picture, number)
            page_path = os.path.join(here, "pages", f"{number:04d}.png")
            page.save(page_path)
            pages.append(page_path)

            pdf_path = os.path.join(here, f"{safe_file_name(name)}.pdf")
            # The tablet decodes a page's whole picture to show it, or its thumbnail: at its full
            # screen size, a PDF of many such pages can fill the notebook app's memory ("Memory
            # full, not loading"). Two thirds of that size is less than half the memory, and the
            # portraits are painted smaller than that anyway.
            images = [Image.open(path).convert("RGB").resize(PDF_PAGE, Image.LANCZOS) for path in pages]
            images[0].save(pdf_path, "PDF", resolution=200.0 * PDF_PAGE[0] / PAGE[0], quality=85, save_all=True, append_images=images[1:])
            log.info("Page %d of %r: %s", number, name, title)

            uploaded, error = self._upload(pdf_path, first=number == 1, folder=folder)
            return {"document": name, "page": number, "uploaded": uploaded, "error": error}

    def _page(self, title, caption, picture, number):
        page = Image.new("RGB", PAGE, "white")
        draw = ImageDraw.Draw(page)
        y = MARGIN
        if title:
            draw.text((MARGIN, y), title, fill="black", font=font(TITLE_SIZE, bold=True))
            y += TITLE_SIZE + 40
        caption_lines = textwrap.wrap(caption, width=58)[:8] if caption else []
        bottom = PAGE[1] - MARGIN - len(caption_lines) * (CAPTION_SIZE + 14) - (30 if caption_lines else 0)
        # The picture as big as fits between the title and the caption
        room = (PAGE[0] - 2 * MARGIN, bottom - y)
        scale = min(room[0] / picture.width, room[1] / picture.height)
        size = (int(picture.width * scale), int(picture.height * scale))
        shown = picture.convert("RGB").resize(size, Image.LANCZOS)
        page.paste(shown, ((PAGE[0] - size[0]) // 2, y))
        y += size[1] + 30
        for line in caption_lines:
            draw.text((MARGIN, y), line, fill="black", font=font(CAPTION_SIZE))
            y += CAPTION_SIZE + 14
        draw.text((PAGE[0] - MARGIN - 60, PAGE[1] - 60), str(number), fill="grey", font=font(32))
        return page

    def _upload(self, pdf_path, first, folder=None):
        """Send the PDF to the cloud: in place of the one sent before, as the same document (its
        pages, and any notes on them, kept), or as a new one the first time. Whether it went,
        and why not."""
        rmapi = shutil.which(self.rmapi) or (self.rmapi if os.path.exists(self.rmapi) else None)
        if not rmapi:
            return False, "rmapi is not installed"
        config = os.path.expanduser("~/.config/rmapi/rmapi.conf")
        if not os.path.exists(config) and not os.environ.get("RMAPI_CONFIG"):
            return False, "rmapi is not linked to the reMarkable account yet (run rmapi once)"
        # Always the same document, its PDF replaced in place (or made, the first time): with
        # --content-only, this rmapi (built from rmapi-src) also adds the new pages to its page
        # list. Never --force: that deletes it and makes another, and a tablet that has opened
        # the old one since sends it back, so that there are two
        tries = [["put", "--content-only"]]
        errors = []
        # A failure can be passing, while the tablet syncs at the same moment: tried again, a little later
        for attempt in range(3):
            if attempt:
                time.sleep(6)
                log.info("Trying again to send %s (attempt %d)", os.path.basename(pdf_path), attempt + 1)
            done, error = self._upload_once(rmapi, pdf_path, tries, folder)
            if done:
                return True, ""
            errors.append(error)
        log.error("Could not send %s to the cloud: %s", pdf_path, " | ".join(errors))
        return False, errors[-1] if errors else "unknown"

    def _check_single(self, rmapi, pdf_path, folder):
        """There should be one companion PDF of the notebook in its folder: warn if there are more"""
        name = os.path.splitext(os.path.basename(pdf_path))[0]
        try:
            done = subprocess.run([rmapi, "ls", folder or "/"], capture_output=True, text=True, timeout=120, stdin=subprocess.DEVNULL)
        except subprocess.TimeoutExpired:
            return
        copies = [line for line in done.stdout.splitlines() if line.strip() == f"[f]\t{name}" or line.strip().endswith(f"\t{name}")]
        if len(copies) > 1:
            log.warning("There are %d documents named %r in %s: only one should be. The tablet may have sent back an old copy.", len(copies), name, folder or "/")

    def _upload_once(self, rmapi, pdf_path, tries, folder):
        """One go at sending it, each way in turn. Whether it went, and the last error."""
        errors = []
        for command in tries:
            # Beside the notebook, in its folder, if the tablet said which
            remote = folder if folder else self.remote_folder
            argv = [rmapi] + command + [pdf_path] + ([remote] if remote and remote != "/" else [])
            started = time.time()
            try:
                done = subprocess.run(argv, capture_output=True, text=True, timeout=120, stdin=subprocess.DEVNULL)
            except subprocess.TimeoutExpired:
                errors.append(f"{' '.join(command)}: timed out")
                continue
            # rmapi warns of documents whose details it cannot read, on every cache refresh: harmless
            output = "\n".join(line for line in (done.stdout + done.stderr).splitlines() if "cannot read metadata" not in line).strip()
            if done.returncode == 0 and "error" not in output.lower():
                log.info("Sent %s to the cloud (%s) with rmapi %s in %.1fs", os.path.basename(pdf_path), folder or "/", " ".join(command), time.time() - started)
                self._check_single(rmapi, pdf_path, folder)
                return True, ""
            errors.append(f"{' '.join(command)} to {folder or '/'}: {output[-300:]}")
        return False, errors[-1] if errors else "unknown"


def safe_file_name(name):
    return "".join(c if c.isalnum() or c in " -_" else "_" for c in name).strip() or "companion"


def as_json(result):
    return json.dumps(result).encode()
