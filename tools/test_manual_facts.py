"""Tests for docs/reference/manual-parity-data.json.

The JSON file stores clean-room facts extracted from the local Soulbringer
manual PDF. These tests guard the private copy for shape, counts, and page
references. They do not read the manual or any original-game resource.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA_PATH = ROOT / "docs" / "reference" / "manual-parity-data.json"
MAX_STRING_LENGTH = 320
PRINTED_PAGES = 32


def load_data() -> dict:
    return json.loads(DATA_PATH.read_text(encoding="utf-8"))


def iter_strings(value: object, path: str = ""):
    if isinstance(value, dict):
        for key, item in value.items():
            yield from iter_strings(item, f"{path}.{key}")
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from iter_strings(item, f"{path}[{index}]")
    elif isinstance(value, str):
        yield path, value


def iter_pages(value: object, path: str = ""):
    if isinstance(value, dict):
        for key, item in value.items():
            child = f"{path}.{key}"
            if key == "page" and isinstance(item, int):
                yield child, item
            elif key == "pages" and isinstance(item, list):
                for index, item in enumerate(item):
                    if isinstance(item, int):
                        yield f"{child}[{index}]", item
            else:
                yield from iter_pages(item, child)
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from iter_pages(item, f"{path}[{index}]")


class ManualParityDataTests(unittest.TestCase):
    def setUp(self) -> None:
        self.data = load_data()

    def test_schema_and_clean_room_shape(self) -> None:
        self.assertEqual(self.data["schema_version"], 1)
        provenance = self.data["provenance"]
        self.assertEqual(provenance["pdf_pages"], 33)
        self.assertEqual(provenance["printed_pages"], PRINTED_PAGES)
        self.assertTrue(provenance["text_layer"])
        self.assertIn("original words", provenance["clean_room_note"])
        self.assertIn("does not contain manual sentences", provenance["clean_room_note"])
        for path, text in iter_strings(self.data):
            self.assertNotIn("\n", text, path)
            self.assertLessEqual(
                len(text),
                MAX_STRING_LENGTH,
                f"{path} exceeds the paraphrase length guard",
            )

    def test_page_references_are_in_range(self) -> None:
        checked = 0
        for path, page in iter_pages(self.data):
            checked += 1
            self.assertGreaterEqual(page, 1, path)
            self.assertLessEqual(page, PRINTED_PAGES, path)
        self.assertGreater(checked, 40)
        section_pages = [
            page
            for section in self.data["sections"]
            for page in section["printed_pages"]
        ]
        self.assertEqual(section_pages, sorted(section_pages))
        self.assertEqual(min(section_pages), 1)
        self.assertEqual(max(section_pages), PRINTED_PAGES)

    def test_menu_and_options_inventory(self) -> None:
        menu_ids = [item["id"] for item in self.data["main_menu"]["items_in_order"]]
        self.assertEqual(
            menu_ids, ["new_game", "load_game", "options", "credits", "quit"]
        )
        controls = self.data["options"]["controls"]
        self.assertEqual(len(controls), 8)
        by_id = {control["id"]: control for control in controls}
        self.assertEqual(
            [value["id"] for value in by_id["blood"]["values"]],
            ["gore", "normal", "off"],
        )
        self.assertEqual(
            [value["id"] for value in by_id["effects"]["values"]],
            ["high", "normal", "low"],
        )
        self.assertEqual(
            [value["id"] for value in by_id["tooltips"]["values"]], ["on", "off"]
        )
        self.assertEqual(
            [value["id"] for value in by_id["text_display"]["values"]],
            ["fast", "medium", "slow", "click"],
        )
        self.assertEqual(
            [value["id"] for value in by_id["always_run"]["values"]], ["on", "off"]
        )
        self.assertEqual(
            {by_id[key]["kind"] for key in ("music", "sfx", "speech")}, {"slider"}
        )
        grid = self.data["inventory"]["grid"]
        self.assertEqual(grid["visible_in_screenshot"]["total"], 25)
        self.assertFalse(grid["text_states_slot_count"])
        self.assertEqual(len(self.data["inventory"]["bottom_boxes"]["actions"]), 3)
        self.assertEqual(self.data["inventory"]["bags"]["max_nesting_levels"], 4)
        self.assertEqual(self.data["inventory"]["bags"]["bag_history_slots"], 4)
        self.assertEqual(self.data["inventory"]["equipment"]["ring_slots"], 2)

    def test_keyboard_tables_and_limits(self) -> None:
        shortcuts = self.data["keyboard_shortcuts"]
        self.assertEqual(len(shortcuts["general_game_keys"]), 5)
        self.assertEqual(len(shortcuts["action_keys"]), 10)
        self.assertEqual(len(shortcuts["camera_keys"]), 5)
        self.assertEqual(len(shortcuts["combat_target_keys_table"]), 4)
        self.assertEqual(len(shortcuts["panel_shortcuts"]), 8)
        panels = {row["keys"][0]: row["action"] for row in shortcuts["panel_shortcuts"]}
        self.assertEqual(
            panels,
            {
                "I": "inventory screen",
                "C": "character screen",
                "M": "combo screen",
                "J": "journal screen",
                "F5": "save game screen",
                "F6": "load game screen",
                "ESC": "options screen",
                "SPACE": "back to game",
            },
        )
        action_keys = {row["action"]: row["keys"] for row in shortcuts["action_keys"]}
        self.assertEqual(
            action_keys["activate action slot"], ["Q", "W", "E", "R", "T"]
        )
        self.assertEqual(
            action_keys["activate combo button"],
            ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"],
        )
        sidebar = self.data["action_sidebar"]
        self.assertEqual(len(sidebar["object_categories"]), 6)
        self.assertEqual(sidebar["max_actions_per_object"], 5)
        self.assertEqual(self.data["combat"]["combos"]["max_actions"], 15)
        self.assertEqual(len(self.data["cursors"]["types"]), 7)
        self.assertEqual(len(self.data["character"]["statistics"]), 5)
        self.assertEqual(len(self.data["magic"]["seculorum"]["elements"]), 5)
        self.assertEqual(len(self.data["weapons"]["damage_types"]), 3)
        self.assertEqual(len(self.data["weapons"]["weapon_families"]), 7)
        self.assertEqual(len(self.data["world"]["realms"]), 3)

    def test_spell_roster_and_quick_start(self) -> None:
        roster = self.data["spell_books_roster"]
        self.assertFalse(roster["exhaustive"])
        self.assertEqual(len(roster["books"]), 4)
        spells = [spell for book in roster["books"] for spell in book["spells"]]
        self.assertEqual(len(spells), roster["totals"]["spells"])
        self.assertEqual(roster["totals"], {"books": 4, "spells": 11})
        for book in roster["books"]:
            self.assertEqual(len(book["spells"]), book["count"])
        elements = set(self.data["magic"]["seculorum"]["elements"])
        for spell in spells:
            if spell["element"] is not None:
                self.assertIn(spell["element"], elements)
        steps = self.data["quick_start_route"]["steps"]
        self.assertEqual([step["step"] for step in steps], list(range(1, 13)))
        self.assertEqual(
            self.data["quick_start_route"]["named_entities"],
            ["Combo1", "Brigand Basher", "Allis Ham's Key", "Ferryman"],
        )
        issues = {issue["id"] for issue in self.data["manual_internal_issues"]}
        self.assertEqual(
            issues,
            {
                "target_arrow_conflict",
                "run_click_wording",
                "foreign_keyboard_localization",
                "spell_list_partial",
                "inventory_count_visual_only",
            },
        )


if __name__ == "__main__":
    unittest.main()
