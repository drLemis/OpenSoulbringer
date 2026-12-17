#!/usr/bin/env python3
"""P6.2 script closure audit: corpus usage vs current session dispatch.

Reads the 69 shipped `.s` scripts (read-only) from the game directory,
`data/script/*.s`, and `data/maps.dat` and `data/nwobj.dat`.

Outputs a JSON report used to write `docs/notes/script-closure.md`.
This script does not modify game files and does not launch the game.

Usage:
  python ghidra/scripts/script_audit_corpus.py <game_root> [out.json]
"""

from __future__ import annotations

import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

# ---------------------------------------------------------------------------
# Current routing status derived from source (src/session/host.rs,
# src/session/ai_combat.rs, src/script/vm.rs, and module command lists).
# ---------------------------------------------------------------------------

VM_OWNED = {
    "set", "add", "addto", "remove", "removemany", "clearflags", "rem",
    "runs", "trytoruns", "runsetup",
}

SESSION_CONTROL = {
    "loadscript", "unloadscript", "logon", "logoff", "pause", "unpause",
    "abort", "cancelabort", "stepmode", "swbp", "off",
}

# Commands with a real session effect (some partial).
SESSION_IMPLEMENTED = {
    "wait", "setpcmodel", "messagesoff", "messageson", "message", "messageid",
    "clearmessage", "changeprofile", "changeprofiletoidentified",
    "changeprofiletonotidentified", "changeprofiletodestiny",
    "changeprofiletonotdestiny", "rememberep", "resetstats", "setcharset",
    "charset",
}

# Session accepted placeholder hooks/counters with no gameplay effect.
SESSION_HOOK = {
    "addmacroentry", "addmacroentryloop", "addhexstone", "hexcompass",
    "dohexstone", "activatehexstone", "qladd", "qladdscroll", "qldelete",
    "qlremove", "addfilter", "addfiltercompleteonsightofplayer", "addcontrol",
    "delaycontrol", "pushcontrol", "popcontrol", "notificationcontrol",
    "setscriptflagcontrol", "switchonscriptflag", "switchonsightofplayer",
    "givesightofplayerto", "toscriptstancecontrol", "tostancecontrol",
    "setlevelset", "setgoodbad", "setmcap", "waituntildamaged",
}

DIALOGUE = {
    "addchoice", "cacheportrait", "changeprofileportrait", "clearchoices",
    "clearmessagequeue", "freezec", "getchoice", "playercontrol", "postmsg",
    "quicksay", "resetchoice", "say", "setchoicetoexit", "unfreezec",
    "unimportantsay", "uucomplete", "uusay", "widescreen",
}

INVENTORY = {
    "awardob", "awardobjtocontainerinbackpack", "awardobjtocontainerinworld",
    "gold+", "gold-", "deleteobjectsinbackpackwithid",
    "deleteobjectinbackpackwithidanddebstr", "deleteobjectsinworldwithid",
    "deleteobjectinworldwithidanddebstr", "makeheld", "getoutheldob",
    "looseob", "setobjinlefthand", "setnoobjinlefthand", "identify",
    "identifyobject", "damageiteminbackpackwithid", "stock", "restock",
    "delstock",
}

ENTITY = {
    "addcharacter", "adddoorkey", "canbehit", "cannotbehit", "clearcharlist",
    "healcharacter", "idoorclosed", "idoorlocked", "idooropen", "killc",
    "lock", "makeinvisible", "makevisible", "notadoor", "placec",
    "rdoorclosed", "rdoorlocked", "rdooropen", "removec", "reveal",
    "setdoorspeed", "setdoorspeedall", "sethp", "setwalktype", "stopc",
    "unlock",
}

AI_SUPPORTED = {
    "engage", "engageandface", "engagepoint", "wander", "wandernotfar",
    "wanderinrectangle", "wanderbutattackonsight", "wanderbutattackifprovoked",
    "restrictedwanderbutattackonsight", "restrictedwanderbutattackifprovoked",
    "brigandcontrol6", "follow", "attackdemo", "attackdemo2",
    "attackdemoifprovoked", "staticattack", "meleeattack", "staticmeleeattack",
    "meleeattackblands", "staticmeleeattackblands", "face", "lookat",
    "lookatfollow", "lookatturn", "lookatturnfollow", "movec", "movecdir",
}

# is_ai_command && unsupported_reason && not excluded by should_route_ai_script_command.
AI_UNSUPPORTED_ERROR = {
    "capture", "tcapture", "tdcapture", "sequenceloops",
    "sequencerandomlyselects", "filter", "runawayfrom", "synchronizewith",
    "spiderattack", "spideron", "spiderbite", "aggressivespider", "movec_1tel",
}

COMBAT_DIRECT = {
    "airdamage", "airdamagena", "awardep", "changexp", "cleardamaged",
    "earthdamage", "earthdamagena", "firedamage", "firedamagena",
    "normaldamage", "normaldamagena", "spiritdamage", "spiritdamagena",
    "subtracthp", "waterdamage", "waterdamagena",
}

# Audio module implements these, but GameSession never routes script audio
# commands; only the dialogue overlap (say/quicksay/unimportantsay/uusay) is
# routed, and that happens through Dialogue.
AUDIO_MODULE = {
    "playsfx", "playsfxperson", "playsfxposid", "playsfxarea", "playsfxobject",
    "playloopsfx", "playloopsfxperson", "playloopsfxposid", "playloopsfxarea",
    "playloopsfxobject", "attachsfx", "attachsfxperson", "attachsfxposid",
    "attachsfxarea", "attachsfxobject", "attachloopsfx",
    "attachloopsfxperson", "attachloopsfxposid", "attachloopsfxarea",
    "attachloopsfxobject", "stopsfx", "fadesfx", "nextareasfxrandom",
    "sampleson", "samplesoff", "playmusic", "playloopedmusic",
}

CONTROL_KEYWORDS = {
    "if", "else", "endif", "while", "endwhile", "switch", "case", "default",
    "endswitch",
}
BLOCK_KEYWORDS = {"setup", "vig", "end"}
COMMENT_DIRECTIVES = {"rem"}

TIMERS = {"onesec", "halfsec", "tenthsec", "tensec", "fivesec", "onemin"}
STATE_WORDS = {
    "speaking", "menuexit", "choice", "creditspaused", "creditsskip",
    "epchanged", "hascrucibusrepairedsomething",
}
PREFIX_PREDICATES = [
    "pos-", "msg-", "cc-", "inarea-", "isdead-", "damaged-", "isinshop-",
    "onmap-", "incombat-", "thislevel-", "ithislevel-", "distfrom-", "lang-",
    "hsactive-", "objinarea-", "isequiped-", "hplessthan-", "cartinarea-",
    "cartxpastposid-", "cartypastposid-", "flying-", "doorstill-", "dooropen-",
    "doorclosed-", "gotore-", "afford-", "isplaying-", "isinvisible-",
    "locked-", "canbehit-", "isfrozen-", "isexamined-",
]

PREDICATE_STATUS = {
    # prefix -> (status, notes)
    "pos-": ("implemented", "entity + inventory fallback"),
    "msg-": ("implemented", "dialogue message condition"),
    "inarea-": ("implemented", "entity area test"),
    "isdead-": ("implemented", "combat hp<1, absent=true"),
    "damaged-": ("implemented", "combat damaged bit"),
    "incombat-": ("implemented", "combat busy || AI in_combat"),
    "thislevel-": ("implemented", "entity current map"),
    "ithislevel-": ("implemented", "entity current map"),
    "distfrom-": ("implemented", "entity distance"),
    "hplessthan-": ("implemented", "entity hp vs CFlags var"),
    "onmap-": ("implemented", "entity character presence"),
    "objinarea-": ("implemented", "entity object placement area"),
    "cartinarea-": ("deferred_false", "cart_position not supplied by session; false unless host"),
    "flying-": ("deferred_false", "falls through to unknown false"),
    "cc-": ("deferred_false", "exact arm 'cc-' unmatched; prefixed atoms fall through false"),
    "gotore-": ("deferred_false", "exact arm 'gotore' unmatched; prefixed atoms fall through false"),
    "hsactive-": ("deferred_false", "exact arm 'hsactive' unmatched; prefixed atoms fall through false"),
    "epchanged": ("deferred_false", "returns false"),
    "creditspaused": ("deferred_false", "returns false"),
    "creditsskip": ("deferred_false", "returns false"),
    "hascrucibusrepairedsomething": ("deferred_false", "returns false"),
    "afford-": ("implemented", "inventory gold >= amount"),
    "isequiped-": ("implemented", "inventory equipment"),
    "isinshop-": ("implemented", "inventory shop stock"),
    "isexamined-": ("implemented", "inventory examined"),
    "isable": ("deferred_false", ""),
    "isplaying-": ("deferred_false", "audio handle_predicate exists but session never routes it"),
    "isinvisible-": ("deferred_false", "falls through unknown false"),
    "lang-": ("implemented", "dialogue language"),
    "locked-": ("implemented", "AI actor locked"),
    "canbehit-": ("implemented", "AI actor can_be_hit"),
    "isfrozen-": ("implemented", "AI actor frozen"),
    "doorstill-": ("implemented", "entity door state"),
    "dooropen-": ("implemented", "entity door state"),
    "doorclosed-": ("implemented", "entity door state"),
    "cartxpastposid-": ("not_in_corpus", "registered original predicate; unimplemented"),
    "cartypastposid-": ("not_in_corpus", "registered original predicate; unimplemented"),
    "speaking": ("implemented", "dialogue speaking"),
    "menuexit": ("implemented", "dialogue menu_exit"),
    "choice": ("implemented", "dialogue last_choice / switch"),
    "hascrucibusrepairedsomething": ("deferred_false", "returns false"),
    "false": ("constant", ""),
    "true": ("constant", ""),
}


def classify_command(name: str) -> str:
    if name in VM_OWNED:
        return "vm"
    if name in SESSION_CONTROL:
        return "session_control"
    if name in SESSION_IMPLEMENTED:
        return "session_implemented"
    if name in DIALOGUE:
        return "dialogue"
    if name in INVENTORY:
        return "inventory"
    if name in ENTITY:
        return "entity"
    if name in AI_SUPPORTED:
        return "ai"
    if name in AI_UNSUPPORTED_ERROR:
        return "ai_unsupported_error"
    if name in COMBAT_DIRECT:
        return "combat"
    if name in SESSION_HOOK:
        return "session_hook"
    if name in AUDIO_MODULE:
        return "audio_unrouted"
    return "unsupported_error"


def tokenize_statement(text: str) -> list[str]:
    tokens: list[str] = []
    cur = []
    in_quote = False
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if in_quote:
            if ch == '"':
                in_quote = False
                tokens.append("".join(cur))
                cur = []
            else:
                cur.append(ch)
            i += 1
            continue
        if ch == '"':
            in_quote = True
            cur = []
            i += 1
            continue
        if ch in " \t":
            if cur:
                tokens.append("".join(cur))
                cur = []
            i += 1
            continue
        cur.append(ch)
        i += 1
    if cur or in_quote:
        tokens.append("".join(cur))
    return tokens


EXPR_OP_RE = re.compile(r"&&|\|\||[!()=<>]")


def expr_tokens(text: str) -> list[str]:
    tokens: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        if text[i] in " \t":
            i += 1
            continue
        m = EXPR_OP_RE.match(text, i)
        if m:
            tokens.append(m.group(0))
            i = m.end()
            continue
        start = i
        while i < n and text[i] not in " \t" and not EXPR_OP_RE.match(text, i):
            i += 1
        tokens.append(text[start:i])
    return tokens


def classify_predicate(atom: str) -> tuple[str, str]:
    low = atom.lower()
    if low in TIMERS:
        return ("timer:" + low, "implemented")
    if low in ("false", "true"):
        return ("constant", "constant")
    if low in ("speaking", "menuexit", "choice"):
        return (low, "implemented")
    if low in ("creditspaused", "creditsskip", "epchanged",
               "hascrucibusrepairedsomething"):
        return (low, "deferred_false")
    for prefix in PREFIX_PREDICATES:
        if low.startswith(prefix):
            status = PREDICATE_STATUS.get(prefix, ("unknown", ""))[0]
            return (prefix, status)
    # Variables are handled by VM atom presence / comparisons.
    if re.match(r"^[A-Za-z_][A-Za-z0-9_.-]*$", atom):
        return ("variable", "vm")
    return ("unknown", "unknown")


def parse_script(path: Path):
    commands: Counter[str] = Counter()
    predicates: Counter[str] = Counter()
    predicate_forms: Counter[str] = Counter()
    switches: Counter[str] = Counter()
    blocks: list[dict] = []
    block_commands: defaultdict[str, Counter[str]] = defaultdict(Counter)
    current_block = None
    comparisons_left = set()
    for lineno, raw in enumerate(path.read_text(encoding="ascii", errors="replace").splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("//") or line.startswith("<<"):
            continue
        parts = line.split(None, 1)
        head = parts[0]
        rest = parts[1].strip() if len(parts) > 1 else ""
        if head.lower() == "rem":
            continue
        low = head.lower()
        if low == "setup":
            current_block = {"kind": "setup", "name": "SETUP", "line": lineno, "condition": None}
            blocks.append(current_block)
            continue
        if low == "vig":
            vparts = line.split(None, 2)
            name = vparts[1] if len(vparts) > 1 else ""
            cond = vparts[2] if len(vparts) > 2 else ""
            current_block = {"kind": "vig", "name": name, "line": lineno, "condition": cond}
            blocks.append(current_block)
            for atom in condition_atoms(cond):
                predicates[atom.lower()] += 1
                kind, _ = classify_predicate(atom)
                predicate_forms[kind] += 1
            for left in comparison_lefts(cond):
                comparisons_left.add(left.lower())
            continue
        if low == "end":
            current_block = None
            continue
        if low in ("if", "while"):
            cond = rest
            for atom in condition_atoms(cond):
                predicates[atom.lower()] += 1
                kind, _ = classify_predicate(atom)
                predicate_forms[kind] += 1
            for left in comparison_lefts(cond):
                comparisons_left.add(left.lower())
            continue
        if low == "switch":
            tok = rest.split()[0] if rest.split() else ""
            tlow = tok.lower()
            if tlow.startswith("rand-"):
                switches["RAND"] += 1
                if current_block:
                    block_commands[current_block["name"] + "#switch"]["RAND"] += 1
            elif tlow == "choice":
                switches["Choice"] += 1
            elif tlow.startswith("flag-"):
                switches["FLAG"] += 1
            else:
                switches["other:" + tok] += 1
            continue
        if low in ("else", "endif", "endwhile", "case", "default", "endswitch"):
            continue
        tokens = tokenize_statement(line)
        if not tokens:
            continue
        cname = tokens[0].lower()
        commands[cname] += 1
        if current_block is not None:
            block_commands[current_block["name"]][cname] += 1
    for block in blocks:
        block["commands"] = dict(sorted(block_commands[block["name"]].items()))
        block["unsupported"] = sorted(
            n for n in block["commands"] if classify_command(n) in (
                "unsupported_error", "ai_unsupported_error", "audio_unrouted",
            )
        )
    return commands, predicates, predicate_forms, switches, blocks


def condition_atoms(cond: str) -> list[str]:
    toks = expr_tokens(cond)
    atoms: list[str] = []
    i = 0
    while i < len(toks):
        tok = toks[i]
        if tok in ("&&", "||", "!", "(", ")", "=", "<", ">"):
            i += 1
            continue
        # If followed by a comparison operator, this is the left variable name,
        # not a predicate atom.
        if i + 1 < len(toks) and toks[i + 1] in ("=", "<", ">"):
            i += 3
            continue
        if re.fullmatch(r"-?\d+", tok):
            i += 1
            continue
        atoms.append(tok)
        i += 1
    return atoms


def comparison_lefts(cond: str) -> list[str]:
    toks = expr_tokens(cond)
    out = []
    for i in range(len(toks) - 1):
        if toks[i + 1] in ("=", "<", ">"):
            out.append(toks[i])
    return out


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    game_root = Path(sys.argv[1])
    out_path = Path(sys.argv[2]) if len(sys.argv) > 2 else None

    script_dir = game_root / "data" / "script"
    map_path = game_root / "data" / "maps.dat"
    nwobj_path = game_root / "data" / "nwobj.dat"

    script_files = sorted(script_dir.glob("*.s"), key=lambda p: p.name.lower())
    print(f"script files: {len(script_files)}")

    cmd_total: Counter[str] = Counter()
    cmd_scripts: defaultdict[str, dict[str, int]] = defaultdict(dict)
    pred_total: Counter[str] = Counter()
    pred_scripts: defaultdict[str, dict[str, int]] = defaultdict(dict)
    pred_form_total: Counter[str] = Counter()
    switch_total: Counter[str] = Counter()
    switch_scripts: defaultdict[str, dict[str, int]] = defaultdict(dict)
    per_script: dict[str, dict] = {}
    all_forms: set[str] = set()
    block_index: dict[str, list[dict]] = defaultdict(list)

    for path in script_files:
        commands, preds, forms, switches, blocks = parse_script(path)
        fname = path.name
        for name, count in commands.items():
            cmd_total[name] += count
            cmd_scripts[name][fname] = count
            all_forms.add(name)
        for atom, count in preds.items():
            pred_total[atom] += count
            pred_scripts[atom][fname] = count
            kind, _ = classify_predicate(atom)
            all_forms.add("atom:" + kind)
        pred_form_total.update(forms)
        for kind, count in switches.items():
            switch_total[kind] += count
            switch_scripts[kind][fname] = count
        for block in blocks:
            if block["kind"] == "vig":
                block_index[block["name"].lower()].append({"file": fname, "line": block["line"], "condition": block["condition"]})
        unsupported = sorted({n for n in commands if classify_command(n) == "unsupported_error"})
        pred_deferred = sorted({
            p for p in preds
            if classify_predicate(p)[1] == "deferred_false"
        })
        pred_forms_deferred = sorted({
            kind for kind in forms
            if any(True for p in preds if classify_predicate(p)[0] == kind and classify_predicate(p)[1] == "deferred_false")
        })
        partial = sorted({
            n for n in commands if classify_command(n) in (
                "session_hook", "session_implemented", "audio_unrouted",
            )
        })
        per_script[fname] = {
            "command_count": sum(commands.values()),
            "unique_commands": len(commands),
            "unsupported_commands": unsupported,
            "unsupported_command_uses": {n: commands[n] for n in unsupported},
            "deferred_predicates": pred_deferred,
            "partial_or_hook_commands": partial,
            "commands": dict(sorted(commands.items())),
            "predicates": dict(sorted(preds.items())),
            "switches": dict(sorted(switches.items())),
            "blocks": [
                {
                    "kind": b["kind"],
                    "name": b["name"],
                    "line": b["line"],
                    "condition": b["condition"],
                    "unsupported": b["unsupported"],
                    "commands": b["commands"],
                }
                for b in blocks
            ],
            "has_setup": any(b["kind"] == "setup" for b in blocks),
            "vig_count": sum(1 for b in blocks if b["kind"] == "vig"),
            "vig_names": [b["name"] for b in blocks if b["kind"] == "vig"],
        }

    # maps.dat
    maps: list[dict] = []
    map_levels = set()
    for raw in map_path.read_text(encoding="ascii", errors="replace").splitlines():
        line = raw.strip()
        if not line:
            continue
        parts = line.split()
        if len(parts) < 4:
            continue
        if len(parts) == 4:
            code, level, map_file, entry = parts
        else:
            # Some lines have an optional folder/subdir token; use last three.
            code, level, map_file, entry = parts[0], parts[1], parts[-2], parts[-1]
            if len(parts) >= 5 and parts[2] not in (map_file,):
                # maps.rs accepts 4 or 5 tokens: code level subdir map_file entry
                level = parts[1]
                map_file = parts[3]
                entry = parts[4]
        maps.append({"code": code, "level": level, "map_file": map_file, "entry": entry})
        map_levels.add(level.lower())
    nwobj_maps = set()
    for raw in nwobj_path.read_text(encoding="ascii", errors="replace").splitlines():
        if not raw or raw[0] in " \t":
            continue
        parts = raw.split()
        if len(parts) >= 10:
            nwobj_maps.add(parts[2].lower())

    script_by_stem = {p.stem.lower(): p.name for p in script_files}
    mapped_scripts = set(script_by_stem[level] for level in map_levels if level in script_by_stem)
    unmapped_scripts = sorted(p.name for p in script_files if p.name not in mapped_scripts)

    # Per-map audit
    map_audit: dict[str, dict] = {}
    for entry in maps:
        level = entry["level"].lower()
        script = script_by_stem.get(level)
        info = {
            "code": entry["code"],
            "level": level,
            "map_file": entry["map_file"],
            "entry": entry["entry"],
            "script": script,
            "in_nwobj": level in nwobj_maps,
        }
        if script:
            ps = per_script[script]
            info["unsupported_commands"] = ps["unsupported_commands"]
            info["unsupported_command_uses"] = ps["unsupported_command_uses"]
            info["deferred_predicates"] = ps["deferred_predicates"]
            info["partial_or_hook_commands"] = ps["partial_or_hook_commands"]
            info["has_setup"] = ps["has_setup"]
            info["vig_count"] = ps["vig_count"]
            info["command_count"] = ps["command_count"]
        map_audit[level] = info

    # "EnteringMap"/"TempSetup" presence
    named_hooks = {
        name: block_index.get(name, [])
        for name in ("initialsetup", "enteringmap", "tempsetup", "run start", "runstartup")
    }

    # Commands used in must-pass eriv/setup paths
    def commands_in_script(name: str) -> list[str]:
        return sorted(per_script.get(name, {}).get("commands", {}).keys())

    # Status summary
    command_status: Counter[str] = Counter()
    corpus_commands = sorted(cmd_total.keys())
    for name in corpus_commands:
        command_status[classify_command(name)] += 1
    predicate_form_status: Counter[str] = Counter()
    universal_atoms = sorted(pred_total.keys())
    atom_status: Counter[str] = Counter()
    for atom in universal_atoms:
        kind, status = classify_predicate(atom)
        atom_status[status] += 1

    report = {
        "summary": {
            "script_files": len(script_files),
            "mapped_scripts": len(mapped_scripts),
            "unmapped_scripts": unmapped_scripts,
            "corpus_distinct_commands": len(corpus_commands),
            "command_status_distinct": dict(sorted(command_status.items())),
            "corpus_command_uses": sum(cmd_total.values()),
            "corpus_distinct_condition_atoms": len(universal_atoms),
            "atom_status_distinct": dict(sorted(atom_status.items())),
            "predicate_form_counts": dict(sorted(pred_form_total.items())),
            "switch_counts": dict(sorted(switch_total.items())),
            "maps_entries": len(maps),
            "nwobj_distinct_maps": len(nwobj_maps),
            "global_unmapped_scripts": unmapped_scripts,
            "named_hooks": named_hooks,
        },
        "command_status": {name: classify_command(name) for name in corpus_commands},
        "commands": {
            name: {
                "count": cmd_total[name],
                "status": classify_command(name),
                "scripts": dict(sorted(cmd_scripts[name].items())),
            }
            for name in corpus_commands
        },
        "all_command_forms_with_status": {
            name: {
                "count": cmd_total.get(name, 0),
                "status": classify_command(name),
            }
            for name in sorted(set(cmd_total) | all_forms if False else set(cmd_total))
        },
        "predicates": {
            atom: {
                "count": pred_total[atom],
                "kind": classify_predicate(atom)[0],
                "status": classify_predicate(atom)[1],
                "scripts": dict(sorted(pred_scripts[atom].items())),
            }
            for atom in universal_atoms
        },
        "switch_forms": {
            kind: {"count": count, "scripts": dict(sorted(switch_scripts[kind].items()))}
            for kind, count in sorted(switch_total.items())
        },
        "per_script": per_script,
        "maps": map_audit,
        "nwobj_only_maps": sorted(nwobj_maps - map_levels),
        "map_only_levels": sorted(map_levels - nwobj_maps),
    }

    if out_path:
        out_path.write_text(json.dumps(report, indent=2, sort_keys=True), encoding="utf-8")
        print(f"wrote {out_path}")
    else:
        print(json.dumps(report["summary"], indent=2, sort_keys=True))
        print("commands by status:")
        for st, n in sorted(command_status.items()):
            print(f"  {st}: {n}")
        print("\nunsupported/error/partial commands:")
        for name in corpus_commands:
            st = classify_command(name)
            if st in ("unsupported_error", "ai_unsupported_error", "audio_unrouted",
                      "session_hook", "session_implemented"):
                print(f"  {name:45s} {st:22s} uses={cmd_total[name]:5d} scripts={len(cmd_scripts[name])}")
        print("\npredicates with status != implemented:")
        for atom in universal_atoms:
            kind, status = classify_predicate(atom)
            if status not in ("implemented", "vm", "constant"):
                print(f"  {atom:45s} {kind:25s} {status:15s} uses={pred_total[atom]:4d}")
        print("\ndeferred predicate forms:")
        for kind, st in sorted(predicate_form_total.items()):
            if kind in ("timer:onesec", "timer:halfsec", "timer:tenthsec", "timer:tensec",
                        "timer:fivesec", "timer:onemin", "variable"):
                continue
            print(f"  {kind}: {st}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
