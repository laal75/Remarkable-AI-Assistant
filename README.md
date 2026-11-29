# reMarkable AI Assistant

An AI assistant that lives in the **normal notebooks** of a **reMarkable Paper Pro** and writes back in handwriting. You write; when you pause or ask, it answers under your writing, corrects mistakes in the margin, marks work, or runs a **Dungeons & Dragons game** with real dice, character sheets, maps and portraits.

It runs on your own hardware: the tablet talks over Wi-Fi to a local model in [LM Studio](https://lmstudio.ai) on a PC, and portraits are painted on that PC's GPU. Nothing is sent to an AI service on the internet.

It is built on [ghostwriter](https://github.com/awwaiid/ghostwriter) by Brock Wilcox.

---

## Contents

- [What it does](#what-it-does)
- [How it fits together](#how-it-fits-together)
- [What you need](#what-you-need)
- [Installation](#installation)
  - [1. LM Studio on the PC](#1-lm-studio-on-the-pc)
  - [2. Build ghostwriter](#2-build-ghostwriter)
  - [3. Put it on the tablet](#3-put-it-on-the-tablet)
  - [4. Configure it on the tablet](#4-configure-it-on-the-tablet)
  - [5. Start it at boot](#5-start-it-at-boot)
  - [6. The AI button in the notebook toolbar](#6-the-ai-button-in-the-notebook-toolbar)
  - [7. Portraits (optional)](#7-portraits-optional)
  - [8. The colour companion PDF (optional)](#8-the-colour-companion-pdf-optional)
  - [9. Start the PC side](#9-start-the-pc-side)
- [Usage](#usage)
- [Settings](#settings)
- [Troubleshooting](#troubleshooting)
- [Updating and removing](#updating-and-removing)
- [Credits and licences](#credits-and-licences)

---

## What it does

### Notebook assistant

- **Answers and corrections.** It answers questions and requests under your newest writing, or flags spelling, grammar, arithmetic and logic mistakes in the margin beside the line. You choose answers, corrections, or both.
- **Writes in handwriting**, with the pen, as real ink in your notebook. Text, tables and drawings can all be written.
- **Light on the notebook.** Letters are written the way a pen writes them, a few strokes each along the middle, not filled in with many short ones: pages stay small, and the notebook app doesn't fill the tablet's memory. For each reply it picks the pen whose line suits the size of the writing: the fineliner (thin, medium or thick) for notes, the marker for big writing.
- **Asked when you want.** It looks at the page when you double-tap the Marker's eraser end, or when you tap **Ask now** in the toolbar panel. It can also look after a pause in your writing.
- **Looks where you point.** Circle or underline something before asking, and it deals with that first.
- **Marks work.** Write "mark them" with a score ("mark them 8"), and it puts a mark beside each answer.
- **Exercises to answer in place.** Ask for sentences to translate (or other short exercises) and each one comes with an empty line under it for your answer. It stays quiet while you fill them in, and marks the answers in their lines when you ask.
- **Finds room.** Answers go under the writing they belong to. When the page is full, it writes smaller, scrolls the page, or uses the next page, as you choose.
- **Remembers** what it wrote, per notebook or per page, so it can follow on from earlier answers.

### D&D game master mode

- **Story.** It tells the story, plays the world and its people, and asks what you do next.
- **Real dice.** Rolls are made on the tablet from its random number source. The AI only chooses which dice, the modifier and the number to beat, and the rolls are written on the page: `d20+1: 19 + 1 = 20 (needs 13: success)`.
- **Characters.** It makes a character with rolled ability scores (4d6, drop the lowest), hit points, armour class, saving throws and skills. It can fill in the official D&D 5e character sheet, open on the screen, in handwriting.
- **A character sheet on any page.** Ask it to use an empty page as your character sheet, and it draws one there, with boxes for everything on a 5e sheet. Write in what you want yourself (a name, a class, some scores), then ask it to fill in the rest: it fills only the empty boxes and works the rest out from what you wrote.
- **The character in play.** Hits, healing, rests, XP, money and gear are kept up to date as the story goes, and the sheet's boxes that change are rubbed out and rewritten: at once if the sheet is open, or else when you next open it.
- **Levelling up.** When a character has the XP, it tells you what the level brings and asks for your choices (ability increases or a feat, subclass, rolled or average hit points), then works everything out again and updates the sheet. It can also draw a class's **level path**: a skill tree from level 1 at the bottom to 20 at the top, to tick off as you go.
- **Rolls by the rules.** Modifiers come from the character sheet, or from monster statistics for common creatures. Advantage and disadvantage are applied, attacks are rolled against armour class, a natural 20 is a critical hit and a natural 1 a miss. Initiative comes first, then the fight goes in that order.
- **The rules' tables.** Every spell, monster, class level, feature, condition and item of the SRD 5.1. Spells are cast through the dice, and each character's spell slots are kept.
- **Campaigns.** A folder in the library is a campaign: every notebook in it shares the story so far, the characters, the sheet, maps and portraits.
- **Shops and game time.** Each shop keeps its stock, its seller, and how it stands with the party (prices from half to half as much again). Each campaign has a clock that moves on with rests and travel, and shops restock on their own day.
- **Standing in the world.** The party's standing with towns, factions and social groups, fame and infamy, make each person's attitude. Talking someone round is rolled for real.
- **Crime, money and travel.** Bounties, fences, fines and trials; banks, letters of credit and loans; towns with wells and waystones to travel between.
- **Random encounters.** On a journey a d20 decides whether the party meets anything (more often in the wild and at night), and a roll on the road's, swamp's, forest's, hills' or mountains' table decides what, with as many foes as the party can handle at its levels. Every monster is from the SRD, so the fight is run by the rules.
- **Fights by the rules.** Each enemy's hit points are kept, and damage comes off for real. Conditions (prone, frightened, poisoned, restrained...) give advantage and disadvantage as the rules say, and so do cover, long range and the Dodge action. A shield doesn't count while a two-handed weapon is in use. Monsters make all their Multiattack, their resistances, immunities and vulnerabilities count, and abilities like a breath weapon recharge on a d6. Creatures of the story that the rules don't have get statistics made for them, kept with the campaign.
- **Class features and concentration.** Limited features (Lay on Hands, Divine Sense, Second Wind, Action Surge, Rage, Ki, Bardic Inspiration...) are spent and come back on short or long rests. Concentration on a spell is kept: a new one ends the old, and damage calls for a Constitution save.
- **Out of character.** Writing in brackets gets its own short "OOC:" answer from a prompt of its own, and then the story carries on.
- **An illustrator.** After each reply, a second AI pass looks at the page and decides whether a picture would help:
  - a **room map** when you reach a new place, with everyone in it. Maps are laid out neatly on a grid, with every symbol in a key under the map and no two things sharing a letter: in the notebook as coloured lines, and in the companion PDF as solid fills that the colour screen shows well;
  - a **battle map** when a fight starts. It keeps the same map as people move, and leaves out anyone who falls;
  - a **portrait** of a notable character the first time they appear, or whenever you ask.
- **Consistent portraits.** A character drawn again keeps the face, hair, armour and colours of their first portrait, using IP-Adapter.
- **A colour companion PDF.** Maps and portraits go, in full colour, into a PDF beside your notebook called "*notebook name* - Maps and Portraits". It's sent through your reMarkable cloud and updated in place as new pages are added. Your story page gets a line like *(Map: page 4 of "Campaign - Maps and Portraits")*.

### Screen

- **Local refresh.** After each piece of text is written, only that part of the screen is refreshed. The whole page doesn't flash, and the text settles at once.

### Also

- **Task manager.** A "Task manager" entry in the library sidebar shows CPU, memory, storage, battery and temperatures, and the busiest programs, with a button to end one (`xovi/system-monitor.qmd` and `xovi/systop`).
- **Recents and Favourites.** The top of My files shows the folders, then two bars of notebooks, PDFs and ebooks: the ones opened last, and the starred ones (`xovi/home-bars.qmd` and `xovi/home-bars.qml`; see [step 6](#6-the-ai-button-in-the-notebook-toolbar)).
  - Tap one to open it. Hold one to select it, as in the library: the usual actions (rename, favourite, tag, duplicate, move, delete) work on it, and taps then add more.
  - A bar slides sideways once a drag has gone far enough, in one step when you lift your finger (no gliding, so the e-paper screen redraws once). The thin scroll bar under it can be tapped anywhere to jump there.
- **Hide tags.** A **Hide tags** button by the sort menu, at the top of My files and in every folder, hides the tag labels drawn over thumbnails; **Show tags** brings them back. The choice is kept across restarts (`xovi/hide-tags.qmd`).
- **Paper Pro Move.** The same, built for the Move's smaller screen with `move/build.sh` and installed with `move/install.sh`; see [move/README.md](move/README.md). Not yet tried on a real Move.

---

## How it fits together

```
 reMarkable Paper Pro                          PC on the same Wi-Fi
 ─────────────────────                         ─────────────────────────────────────────
 ghostwriter (service)  ── page image ──────▶  LM Studio: a vision + tool-calling model
   writes with the pen  ◀── what to write ───
   rolls the dice
                        ── portrait / map ───▶  portrait server (tools/portrait_server.py)
 AI button + panel                                SDXL-Turbo + IP-Adapter on the GPU
   (xovi patch)                                   builds the companion PDF
   gwctl (settings)                                  │ rmapi (patched)
                                                     ▼
 notebook + "… - Maps and Portraits" PDF  ◀── reMarkable cloud sync
```

- **On the tablet:**
  - `ghostwriter` runs as a service. It takes a screenshot of the page, asks the model, and writes the answer with the pen.
  - A toolbar patch adds an **AI** button and a settings panel to every notebook.
  - `gwctl` changes the settings.
- **On the PC:**
  - LM Studio runs the language model.
  - `startup.sh` starts the portrait server, which paints portraits and assembles the companion PDF.
  - `rmapi` sends the PDF to your reMarkable cloud.

The portrait server and companion PDF are optional. Without them, the assistant and the D&D mode still work, and maps and portraits are drawn in the notebook with the pen instead.

---

## What you need

### The tablet

- **A reMarkable Paper Pro**, on software version **3.29** (built and tested on 3.29.1).
  - The toolbar patch is tied to that version. After a software update it may need setting up again; see [Troubleshooting](#troubleshooting).
- **SSH access as root.**
  - On the tablet, open **Settings → General → Help → Copyrights and licenses**. The root password and the tablet's IP address are shown near the bottom.
  - Connect with `ssh root@<tablet-ip>`. Over the USB cable, the address is `10.11.99.1`.
- **On the same Wi-Fi network as the PC.**

### The PC

- **Hardware and software:**
  - a PC on Linux (other systems can run LM Studio, but `startup.sh` is a bash script);
  - LM Studio, with a model that understands **images** and supports **tool calling**. A 12B–27B vision model works well; smaller ones are faster but less reliable.
- **For portraits:**
  - an NVIDIA GPU with about 10 GB of free memory;
  - a Python with PyTorch and CUDA;
  - about 10 GB of disk for the models.
- **For the companion PDF:** a reMarkable cloud account, with the tablet signed in to it.
- **To build:** [Rust](https://rustup.rs) for ghostwriter, and [Go](https://go.dev) for rmapi.

---

## Installation

The PC-side programs expect one folder that holds everything, here called `AI-Assistant`:

```
AI-Assistant/
  startup.env        this machine's settings (startup.sh asks for them the first time)
  ghostwriter/       this repository
  models/
    sdxl-turbo/      the portrait model
    ip-adapter/      keeps characters looking the same
  python-libs/       the diffusers library
  bin/rmapi          sends the companion PDF to the reMarkable cloud
  rmapi-src/         rmapi's source, with this project's patch
  data/              portraits, companion PDFs and the server log (made as it runs)
```

Start by making the folder and getting this repository into it:

```sh
mkdir -p ~/AI-Assistant && cd ~/AI-Assistant
git clone https://github.com/laal75/Remarkable-AI-Assistant ghostwriter
```

### 1. LM Studio on the PC

1. Install [LM Studio](https://lmstudio.ai) and download a vision model with tool calling.
2. Load the model.
3. Open the **Developer** tab and start the server, with **Serve on Local Network** on. The default port is 1234.
4. Note the model's identifier as LM Studio shows it, and the PC's IP address on your Wi-Fi.

Check from the tablet, over SSH, that it can reach the server:

```sh
wget -qO- http://<pc-ip>:1234/v1/models
```

### 2. Build ghostwriter

The Paper Pro is a 64-bit ARM (aarch64) device.

**On a 64-bit ARM Linux PC**, build directly:

```sh
cd ~/AI-Assistant/ghostwriter
cargo build --release
# the program is target/release/ghostwriter
```

**On an ordinary x86 PC**, cross-compile with [cross](https://github.com/cross-rs/cross):

```sh
cargo install cross
cross build --release --target aarch64-unknown-linux-gnu
# the program is target/aarch64-unknown-linux-gnu/release/ghostwriter
```

### 3. Put it on the tablet

Copy the program, the AI's instructions (the `notebook_*.json` prompts), the control script and the services into `/home/root/ghostwriter` on the tablet:

```sh
cd ~/AI-Assistant/ghostwriter
ssh root@<tablet-ip> mkdir -p /home/root/ghostwriter
scp target/release/ghostwriter \
    prompts/notebook_assistant.json prompts/notebook_answers.json prompts/notebook_corrections.json \
    prompts/notebook_dm.json prompts/notebook_illustrator.json \
    xovi/gwctl xovi/ghostwriter.service xovi/xovi-autostart.service xovi/xovi-autostart.sh \
    xovi/install-services.sh xovi/ai-button.svg xovi/ai-button-busy.svg xovi/ai-button-next.svg \
    root@<tablet-ip>:/home/root/ghostwriter/
ssh root@<tablet-ip> 'chmod +x /home/root/ghostwriter/ghostwriter /home/root/ghostwriter/gwctl /home/root/ghostwriter/*.sh'
```

(If you cross-compiled, copy `target/aarch64-unknown-linux-gnu/release/ghostwriter` instead.)

### 4. Configure it on the tablet

Create `/home/root/.ghostwriter.toml` on the tablet, filling in your PC's address and model:

```toml
# ghostwriter settings (edit, then: systemctl restart ghostwriter)
engine = "openai"                                   # LM Studio speaks the OpenAI API
engine_base_url = "http://<pc-ip>:1234"             # without /v1
model = "<the model identifier in LM Studio>"
prompt = "/home/root/ghostwriter/notebook_assistant.json"
reasoning_effort = "none"     # no hidden thinking: answers in seconds
pen = "fit"                   # fit: per reply, the fineliner or marker that suits the writing's size
letters = "pen"               # pen: a few strokes a letter; filled: filled in (many strokes, big pages)
trigger_on_pause = 0          # seconds of pause before it looks by itself; 0: only when asked
summon_with_eraser = true     # two quick taps of the eraser end ask for a reply
corner_trigger = false        # the top-right corner is the notebook's close button
trigger_corner = "UR"
keep_pen = false              # false: switch pen 2 to the pen it needs, and back after
no_keyboard = true            # ink only: no typed progress note
memory = "notebook"           # off | notebook | page
text_size = "medium"          # small | medium | large
when_full = "shrink"          # shrink | scroll | next_page
refresh_after_reply = true
refresh_style = "area"        # area | page
draw_maps = true              # D&D: the illustrator draws maps and portraits by itself
companion = true              # D&D: maps and portraits go to the colour companion PDF
log_level = "info"
# image_url = "http://<pc-ip>:7861"   # the portrait server; by default the LM Studio PC on port 7861
```

Try it by hand first:

```sh
cd /home/root/ghostwriter && OPENAI_API_KEY=local ./ghostwriter
```

Open a notebook, write a question, then tap the Marker's eraser end twice quickly on the screen. The answer should appear in handwriting under the question. Press Ctrl+C to stop it.

### 5. Start it at boot

On the Paper Pro, files written to `/etc` are forgotten at reboot. `install-services.sh` writes the two services to the real system partition, so they survive:

```sh
ssh root@<tablet-ip> /home/root/ghostwriter/install-services.sh
ssh root@<tablet-ip> 'systemctl start ghostwriter && systemctl status ghostwriter --no-pager'
```

- **ghostwriter.service** runs the assistant.
- **xovi-autostart.service** starts xovi, for the AI button (next step), at boot. It has two safety nets:
  - it only starts on the software version it was set up for;
  - if a start ever fails, it turns itself off, so the tablet can't get stuck restarting.

A reMarkable software update replaces the system partition, so run `install-services.sh` again after one.

### 6. The AI button in the notebook toolbar

The button and its panel are a patch to the notebook app, applied by [xovi](https://github.com/asivery/xovi) with these extensions:

- **qt-resource-rebuilder**, which applies QML patches (`.qmd` files);
- **qt-command-executor**, which lets the panel run `gwctl`.

1. Install xovi and the two extensions on the tablet, following the xovi documentation. Build or download them for the Paper Pro (aarch64). Then generate the hashtable for your software version with `/home/root/xovi/rebuild_hashtable`.
2. Copy the patch into place:

   ```sh
   scp xovi/ghostwriter-button.qmd root@<tablet-ip>:/home/root/xovi/exthome/qt-resource-rebuilder/
   ```

   For the library extras, copy their patches too, and the Recents and Favourites bars' own file (it's read afresh each time My files is shown, so changing it needs no restart):

   ```sh
   scp xovi/system-monitor.qmd xovi/home-bars.qmd xovi/hide-tags.qmd \
       root@<tablet-ip>:/home/root/xovi/exthome/qt-resource-rebuilder/
   scp xovi/home-bars.qml xovi/systop xovi/system-icon.svg root@<tablet-ip>:/home/root/ghostwriter/
   ```

3. Mark this software version as set up, so xovi starts at boot:

   ```sh
   ssh root@<tablet-ip> /home/root/ghostwriter/xovi-autostart.sh accept-os
   ```

4. Start xovi now. This restarts the notebook app, which takes about 20 seconds and returns to the library:

   ```sh
   ssh root@<tablet-ip> /home/root/xovi/start
   ```

Open a notebook: an **AI** button is now in the toolbar.

### 7. Portraits (optional)

Portraits are painted on the PC with SDXL-Turbo, and kept consistent with IP-Adapter. Download the models into `AI-Assistant/models` with the [Hugging Face CLI](https://huggingface.co/docs/huggingface_hub/guides/cli). They need about 10 GB. Read and accept each model's licence on Hugging Face first.

```sh
cd ~/AI-Assistant/models
hf download stabilityai/sdxl-turbo --local-dir sdxl-turbo \
   --include "model_index.json" "scheduler/*" "tokenizer/*" "tokenizer_2/*" \
             "text_encoder/config.json" "text_encoder/model.fp16.safetensors" \
             "text_encoder_2/config.json" "text_encoder_2/model.fp16.safetensors" \
             "unet/config.json" "unet/diffusion_pytorch_model.fp16.safetensors" \
             "vae/config.json" "vae/diffusion_pytorch_model.fp16.safetensors"
hf download h94/IP-Adapter --local-dir ip-adapter \
   sdxl_models/ip-adapter-plus_sdxl_vit-h.safetensors \
   models/image_encoder/config.json models/image_encoder/model.safetensors
```

Install the `diffusers` library into its own folder, so that it doesn't change the Python environment it runs on:

```sh
<python-with-torch> -m pip install --target ~/AI-Assistant/python-libs --no-deps diffusers==0.39.0
```

That Python also needs `transformers`, `safetensors`, `opencv-python`, `numpy` and `Pillow`.

### 8. The colour companion PDF (optional)

The companion PDF is sent to your reMarkable cloud with [rmapi](https://github.com/ddvk/rmapi). Use the version with this project's patch: `patches/rmapi-pdf-page-list.patch`.

- **Why the patch is needed:** without it, updating the PDF either leaves the tablet showing the old pages, or makes duplicate copies when the PDF is open on the tablet.
- **What it does:** it makes `put --content-only` also update the document's page list, so the same document is updated in place.

```sh
cd ~/AI-Assistant
git clone https://github.com/ddvk/rmapi rmapi-src
cd rmapi-src
git checkout 74a8e2e
git apply ../ghostwriter/patches/rmapi-pdf-page-list.patch
mkdir -p ../bin && go build -o ../bin/rmapi .
../bin/rmapi        # once: link it to your account
```

The last command prints a link to your reMarkable account page. Get a one-time code there and enter it. When rmapi shows its prompt, type `exit`.

It may print `cannot read metadata` errors about some of your documents. They're harmless: rmapi can't read some newer document details, and it leaves those documents untouched.

The companion PDF is put in the same folder as its notebook.

### 9. Start the PC side

```sh
~/AI-Assistant/ghostwriter/startup.sh
```

The first time, it asks for:

- the tablet's address (its Wi-Fi IP, or `10.11.99.1` over USB);
- the Python with PyTorch and CUDA, for portraits.

It keeps the answers in `AI-Assistant/startup.env`, outside the repository. Run `startup.sh setup` to change them later.

Each time it runs, it:

- makes sure LM Studio's server is running;
- starts the portrait server in the background (it keeps running after you close the terminal);
- checks that rmapi is linked;
- checks the tablet: that ghostwriter is running, and that the tablet can reach LM Studio and the portrait server.

```
startup.sh            start everything, then check
startup.sh status     what is running, here and on the tablet
startup.sh stop       stop the portrait server (LM Studio is left running)
startup.sh restart    stop, then start
startup.sh logs       follow the portrait server's log
startup.sh setup      ask for this machine's settings again
```

Run `startup.sh` after each restart of the PC.

---

## Usage

### Asking for a reply

- **Double-tap the eraser end** of the Marker on the screen, two quick taps. ghostwriter looks at the page and replies.
- **Or tap AI → Ask now** in the notebook toolbar.
- **Or let it look by itself:** set "Look at the page after a pause of" in the panel, for example 4 seconds.

While it's working, the AI button is circled. Don't write until the circle goes, or it will stop and leave the answer out.

### Writing to it

- **Questions and requests:** write them under your notes, then ask. The answer goes under them.
- **Corrections:** in corrections mode, it checks your newest writing and notes any mistakes beside the line.
- **Point at something:** circle or underline it, then ask. It deals with that first.
- **Tables:** ask for a table ("table of the planets and their moons") and it draws one.
- **Marking:** write the answers, then "mark them" (or "mark them 8" for a score) and ask. A mark goes beside each answer.
- **Ask again:** if an answer comes out wrong, ask again, and it does it again in full.

### Playing D&D

Choose **D&D game master** in the panel's mode setting.

- **Play** by writing what your character does or says ("I push open the door and step into the chapel"), then ask. The game master writes what happens and asks what you do.
- **Make a character:** write "Make me a character: a human paladin called Aldric, male". It rolls the ability scores for real and writes the character sheet.
  - **The official sheet:** open the D&D 5e character sheet PDF, so the whole of page 1 shows. Tap **AI → Use this page as character sheet**, and it fills in the boxes.
  - **From any page:** the AI uses the character and the kept sheet for stats, modifiers, hit points and armour class.
- **Dice:** when chance decides something, it rolls real dice and writes the rolls on the page, then says what happens. You can also roll from the panel: **d4, d6, d8, d12, d20**.
- **Maps and portraits:** after each reply, the illustrator decides whether to draw:
  - a room map when you reach a new place;
  - a battle map when a fight starts, updated with everyone where they are now;
  - a portrait of each notable character the first time they appear.

  Ask outright with "draw a map of this room" or "draw a portrait of the old woman", or with the panel's **Draw a map** and **Draw a portrait** buttons.
- **Where pictures go:**
  - **With the companion PDF on:** they go into "*notebook name* - Maps and Portraits", in full colour, beside the notebook. Open it from the library to look; new pages appear after the tablet's next sync.
  - **With it off:** they're drawn with the pen on the next empty page of the notebook. An arrow under the AI button then shows that something is waiting there.
- **Rules questions:** ask "how does grappling work?" and it answers briefly.

### Writing to it from a computer

Everything in the panel can also be done over SSH with `gwctl`:

```sh
ssh root@<tablet-ip> /home/root/ghostwriter/gwctl status
```

---

## Settings

Every setting is in the AI panel. In D&D mode, some are under **More settings**. They can also be changed with `gwctl`, and they're kept in `/home/root/.ghostwriter.toml`.

| Panel setting | `gwctl` | Choices |
|---|---|---|
| On / off | `gwctl toggle` | Off stays off across restarts |
| Ask now | `gwctl summon` | |
| Mode | `gwctl mode <m>` | `both` (answers and corrections), `answers`, `corrections`, `dnd` |
| Look at the page after a pause of | `gwctl pause <s>` | 1–30 seconds, or `off` (only when asked) |
| Remembers what it wrote | `gwctl memory <m>` | `off`, `notebook`, `page` |
| Text size | `gwctl size <s>` | `small`, `medium`, `large`, or a percentage 50–200 |
| When the answer does not fit | `gwctl full <f>` | `shrink` (write smaller), `scroll` (scroll the page up), `page` (next page) |
| Refresh the screen after a reply | `gwctl refresh <r>` | `area` (only where it wrote), `page` (the whole screen), `off` |
| Roll a die (D&D) | `gwctl roll <d>` | `d4`, `d6`, `d8`, `d10`, `d12`, `d20`, `d100` |
| Use this page as character sheet (D&D) | `gwctl sheet` | |
| Draw a map / Draw a portrait (D&D) | `gwctl ask map` / `gwctl ask portrait` | |
| Draw maps and portraits by itself (D&D) | `gwctl maps <on/off>` | |
| Maps and portraits go to (D&D) | `gwctl companion <on/off>` | `on`: the colour PDF; `off`: this notebook |

---

## Troubleshooting

**Nothing happens when I ask.**
- Check that the AI button isn't set to off.
- Run `startup.sh status` on the PC: it shows whether ghostwriter is running and whether the tablet can reach LM Studio.
- Look at the tablet's log with `ssh root@<tablet-ip> journalctl -u ghostwriter -n 50`.

**The tablet can't be reached.**
- It may be asleep, or on another Wi-Fi network.
- With a low battery, it may turn Wi-Fi off to save power.
- The USB cable works too: the tablet is at `10.11.99.1` over USB.

**The AI button is missing.**
- After a reMarkable software update:
  1. Regenerate the hashtable with `/home/root/xovi/rebuild_hashtable`.
  2. Check the patch still loads: `journalctl -u xochitl | grep qmldiff`.
  3. Run `/home/root/ghostwriter/xovi-autostart.sh accept-os`.
- If an automatic start failed once, autostart turns itself off. Turn it back on with `xovi-autostart.sh enable`.

**Answers are slow.**
- Unload other models in LM Studio, and keep `reasoning_effort = "none"`.
- A smaller vision model is faster.

**The first portrait takes about a minute.**
- That's the model loading.
- After that, a portrait takes 4–11 seconds, plus the upload and the tablet's sync.
- The model is unloaded after 30 minutes unused.

**The companion PDF didn't update.**
- New pages appear after the tablet syncs. Close and reopen the PDF.
- `startup.sh logs` shows each upload.
- If two copies ever appear, the log warns about it. Move the extra one to the trash.

**rmapi prints `cannot read metadata` errors.**
- They're harmless. See [step 8](#8-the-colour-companion-pdf-optional).

---

## Updating and removing

### Updating

1. Pull the new version and build it again.
2. Copy `ghostwriter` and any changed prompts, scripts or `.qmd` file to the tablet, as in step 3.
3. Run `systemctl restart ghostwriter` on the tablet.
4. If the `.qmd` changed, run `/home/root/xovi/start` too. This restarts the notebook app.

### After a reMarkable software update

1. Run `/home/root/ghostwriter/install-services.sh`.
2. Regenerate the xovi hashtable.
3. Run `/home/root/ghostwriter/xovi-autostart.sh accept-os` once the button works.

### Turning it off

Switch it off with the AI button, or `gwctl toggle`. It stays off across restarts.

### Removing it

On the tablet:

```sh
systemctl disable --now ghostwriter xovi-autostart
rm -rf /home/root/ghostwriter /home/root/.ghostwriter.toml
cd /home/root/xovi/exthome/qt-resource-rebuilder
rm -f ghostwriter-button.qmd system-monitor.qmd home-bars.qmd hide-tags.qmd
systemctl restart xochitl
```

Notebook memory is kept in `/home/root/ghostwriter/memory`, so the commands above remove it too.

The two service files that `install-services.sh` wrote stay in the system partition until the next reMarkable software update. With the folder gone, they do nothing.

---

## Credits and licences

- **[ghostwriter](https://github.com/awwaiid/ghostwriter)** by Brock Wilcox and contributors: the base of this project, MIT. Its original README is in the ghostwriter repository.
- **This project:** MIT; see `LICENSE`.
- **The toolbar patch** (`xovi/ghostwriter-button.qmd`): uses the toolbar button approach of [rmitchellscott/xovi-qmd-extensions](https://github.com/rmitchellscott/xovi-qmd-extensions), GPL-3.0-only, as noted in the file.
- **The library patches** (`xovi/system-monitor.qmd`, `home-bars.qmd`, `hide-tags.qmd`, `home-bars.qml`): GPL-3.0-only, as noted in each file. The task manager's sidebar entry is made as [rm-appload](https://github.com/asivery/rm-appload)'s is.
- **[xovi](https://github.com/asivery/xovi)** and its extensions, by asivery.
- **[rmapi](https://github.com/ddvk/rmapi)** (AGPL-3.0): this repository holds only a patch to it, in `patches/`.
- **Patrick Hand**, the handwriting font: SIL Open Font License; see `fonts/OFL.txt`.
- **[SDXL-Turbo](https://huggingface.co/stabilityai/sdxl-turbo)** (Stability AI) and **[IP-Adapter](https://huggingface.co/h94/IP-Adapter)**: not included. Downloaded by you, under their own licences.
- **D&D 5e:** the official character sheet is by Wizards of the Coast and is not included. The field positions in `prompts/sheet_5e.json` are used to write into it.
- **SRD 5.1:** this work includes material taken from the System Reference Document 5.1 ("SRD 5.1") by Wizards of the Coast LLC, available at https://dnd.wizards.com/resources/systems-reference-document. The SRD 5.1 is licensed under the Creative Commons Attribution 4.0 International License (CC-BY-4.0): https://creativecommons.org/licenses/by/4.0/. That material is the spells, monsters, classes, features, conditions, equipment, magic items and rules in `prompts/srd_*.json` and `prompts/monsters_srd.json`.
- **[5e-database](https://github.com/5e-bits/5e-database)** (MIT, Copyright (c) 2018-2020 Adrian Padua, Christopher Ward): the SRD tables were made from it with `tools/srd_tables.py`.

reMarkable and Paper Pro are trademarks of reMarkable AS. This project isn't affiliated with reMarkable, Wizards of the Coast, or LM Studio.
