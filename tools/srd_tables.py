#!/usr/bin/env python3
"""Turn the 5e-database tables (https://github.com/5e-bits/5e-database, src/2014/en) into the
compact tables the game master uses, in prompts/:

  srd_spells.json    every spell: level, school, classes, casting, damage and healing dice, saves
  srd_monsters.json  every monster: what rolls need, and a line of what else it can do
  srd_classes.json   each class level by level: proficiency, features, spell slots
  srd_rules.json     features, conditions, equipment, magic items and rules sections, by name

The material is from the System Reference Document 5.1 by Wizards of the Coast LLC, licensed
under CC-BY-4.0 (https://creativecommons.org/licenses/by/4.0/).

  python3 -I tools/srd_tables.py <folder with the 5e-SRD-*.json files> prompts
"""
import json
import re
import sys

src, out = sys.argv[1], sys.argv[2]


def load(name):
    with open(f"{src}/5e-SRD-{name}.json") as f:
        return json.load(f)


def text(parts):
    if isinstance(parts, list):
        return "\n".join(p for p in parts if isinstance(p, str)).strip()
    return (parts or "").strip()


def save(name, value):
    with open(f"{out}/{name}", "w") as f:
        json.dump(value, f, ensure_ascii=False, separators=(",", ":"))
        f.write("\n")


CREDIT = "This work includes material taken from the System Reference Document 5.1 (\"SRD 5.1\") by Wizards of the Coast LLC, licensed under CC-BY-4.0. Tables from the 5e-database project (MIT)."

# Spells
spells = []
for s in load("Spells"):
    damage = s.get("damage") or {}
    if isinstance(damage, list):
        damage = damage[0] if damage else {}
    spells.append({
        "name": s["name"],
        "level": s["level"],
        "school": s["school"]["name"],
        "classes": [c["name"] for c in s.get("classes", [])],
        "casting_time": s.get("casting_time", ""),
        "range": s.get("range", ""),
        "components": "".join(s.get("components", [])) + (f" ({s['material']})" if s.get("material") else ""),
        "duration": s.get("duration", ""),
        "concentration": s.get("concentration", False),
        "ritual": s.get("ritual", False),
        "text": text(s.get("desc")),
        "higher": text(s.get("higher_level")),
        "damage_type": (damage.get("damage_type") or {}).get("name", ""),
        "damage_at_slot": damage.get("damage_at_slot_level", {}),
        "damage_at_level": damage.get("damage_at_character_level", {}),
        "heal_at_slot": s.get("heal_at_slot_level", {}),
        "save": ((s.get("dc") or {}).get("dc_type") or {}).get("name", ""),
        "save_success": (s.get("dc") or {}).get("dc_success", ""),
        "attack": s.get("attack_type", ""),
    })
save("srd_spells.json", {"credit": CREDIT, "spells": spells})

# Monsters
def modifier(score):
    return (score - 10) // 2

monsters = []
for m in load("Monsters"):
    stealth = next((p["value"] for p in m.get("proficiencies", []) if p["proficiency"]["index"] == "skill-stealth"), modifier(m["dexterity"]))
    attacks = []
    for action in m.get("actions", []):
        if "attack_bonus" not in action:
            continue
        dice = [d for d in action.get("damage", []) if "damage_dice" in d]
        if not dice:
            continue
        damage = " plus ".join(f"{d['damage_dice']} {d['damage_type']['name'].lower()}" for d in dice if d.get("damage_type"))
        attacks.append({"name": action["name"], "bonus": action["attack_bonus"], "damage": damage or dice[0]["damage_dice"]})
    other = [a["name"] for a in m.get("actions", []) if "attack_bonus" not in a and a["name"] != "Multiattack"]
    special = [a["name"] for a in m.get("special_abilities", [])]
    multi = next((a["desc"] for a in m.get("actions", []) if a["name"] == "Multiattack"), "")
    notes = []
    if multi:
        notes.append(multi)
    if special:
        notes.append("traits: " + ", ".join(special))
    if other:
        notes.append("other actions: " + ", ".join(other))
    for key, label in (("damage_resistances", "resists"), ("damage_immunities", "immune to"), ("damage_vulnerabilities", "vulnerable to")):
        if m.get(key):
            notes.append(f"{label} {', '.join(m[key])}")
    # Saving throws: the ability's modifier, or the proficient bonus the statistics give
    saves = {}
    for ability, key in (("STR", "strength"), ("DEX", "dexterity"), ("CON", "constitution"), ("INT", "intelligence"), ("WIS", "wisdom"), ("CHA", "charisma")):
        saves[ability] = modifier(m[key])
    for p in m.get("proficiencies", []):
        index = p["proficiency"]["index"]
        if index.startswith("saving-throw-"):
            saves[index.split("-")[-1].upper()] = p["value"]
    monsters.append({
        "name": m["name"],
        "saves": saves,
        "ac": m["armor_class"][0]["value"],
        "hp": m["hit_points"],
        "dex": modifier(m["dexterity"]),
        "passive_perception": m["senses"].get("passive_perception", 10),
        "stealth": stealth,
        "xp": m.get("xp", 0),
        "cr": m.get("challenge_rating", 0),
        "kind": f"{m['size']} {m['type']}",
        "attacks": attacks,
        "notes": "; ".join(notes),
    })
save("srd_monsters.json", {"credit": CREDIT, "monsters": monsters})

# Classes, level by level
classes = {}
for c in load("Classes"):
    classes[c["index"]] = {
        "name": c["name"],
        "hit_die": c["hit_die"],
        "spellcasting": ((c.get("spellcasting") or {}).get("spellcasting_ability") or {}).get("name", ""),
        "levels": {},
    }
subclasses = {}
for level in load("Levels"):
    if level.get("subclass"):
        sub = subclasses.setdefault((level["class"]["index"], level["subclass"]["name"]), {})
        sub[str(level["level"])] = [f["name"] for f in level.get("features", [])]
        continue
    cls = classes[level["class"]["index"]]
    casting = level.get("spellcasting") or {}
    slots = [casting.get(f"spell_slots_level_{n}", 0) for n in range(1, 10)]
    cls["levels"][str(level["level"])] = {
        "prof": level.get("prof_bonus", 2),
        "features": [f["name"] for f in level.get("features", [])],
        "slots": slots,
        "cantrips": casting.get("cantrips_known", 0),
        "spells_known": casting.get("spells_known", 0),
    }
for (cls, name), levels in subclasses.items():
    classes[cls].setdefault("subclasses", []).append({"name": name, "levels": {level: features for level, features in levels.items() if features}})
save("srd_classes.json", {"credit": CREDIT, "classes": list(classes.values())})

# Everything else, to look up by name
entries = []
for f in load("Features"):
    entries.append({"kind": "feature", "name": f["name"], "about": f"{f['class']['name']} level {f['level']}" + (f", {f['subclass']['name']}" if f.get("subclass") else ""), "text": text(f.get("desc"))})
for c in load("Conditions"):
    entries.append({"kind": "condition", "name": c["name"], "about": "condition", "text": text(c.get("desc"))})
for e in load("Equipment"):
    about = [e.get("equipment_category", {}).get("name", "")]
    if e.get("cost"):
        about.append(f"{e['cost']['quantity']} {e['cost']['unit']}")
    if e.get("damage"):
        about.append(f"{e['damage']['damage_dice']} {e['damage']['damage_type']['name'].lower()}")
    if e.get("armor_class"):
        ac = e["armor_class"]
        about.append(f"AC {ac['base']}" + (" + Dex" + (f" (max {ac['max_bonus']})" if ac.get("max_bonus") else "") if ac.get("dex_bonus") else ""))
    if e.get("properties"):
        about.append(", ".join(p["name"] for p in e["properties"]))
    entries.append({"kind": "item", "name": e["name"], "about": "; ".join(a for a in about if a), "text": text(e.get("desc"))})
for i in load("Magic-Items"):
    entries.append({"kind": "magic item", "name": i["name"], "about": f"{i.get('equipment_category', {}).get('name', '')}, {(i.get('rarity') or {}).get('name', '')}", "text": text(i.get("desc"))})
for r in load("Rule-Sections"):
    entries.append({"kind": "rule", "name": r["name"], "about": "rules", "text": re.sub(r"^#+ .*\n", "", r.get("desc", "")).strip()})
for t in load("Traits"):
    entries.append({"kind": "trait", "name": t["name"], "about": "racial trait of " + ", ".join(r["name"] for r in t.get("races", [])), "text": text(t.get("desc"))})
save("srd_rules.json", {"credit": CREDIT, "entries": entries})

print(f"{len(spells)} spells, {len(monsters)} monsters, {len(classes)} classes, {len(entries)} other entries")
