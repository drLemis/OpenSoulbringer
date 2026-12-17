# Original-game capture session 2 (2026-12-17)

Status: partial. Three `640x480` client-area captures are saved under `captures/original/`. Five requested screens were not reached because the desktop was locked at session start.

## Recipe reminder

Use the verified recipe from `docs/setup/windowed-soundless.md` section 8.

- `%APPDATA%\GOG\SoulBringer\Config.ini`: `[Video] Windowed=1`, `WindowWidth=640`, `WindowHeight=480`, `ScaleMode=0`, then `[Misc] SkipIntro=1`.
- `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini`: `Device=4`.
- `flags.dat` lines 11 and 12: `SFX=0`, `MUSIC=0` (bytes `0x73` and `0x7C` set to `0x30`).
- `DDrawCompat-SoulbringeVCnoeax.ini`: unchanged (`FullscreenMode = borderless`, `LogLevel = info`).
- Launch: `Start-Process -FilePath 'E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe' -WorkingDirectory 'E:\SteamLibrary\steamapps\common\Soulbringer'`.

For loading, copy `data\save.dat` to `data\save\save.dat` and copy the `save-1` files (`s_main.sav`, `s_ai.sav`, `s_script.sav`) into the empty slot folders. Remove both temporary changes after the run.

## Session 2 blocker

Session 2 applied the recipe and temporary save setup, but the Windows desktop was on `Windows Default Lock Screen`. The test launch created the true `656x519` game window (`640x480` client), yet the window could not get foreground and no mouse or keyboard input reached it. The test process was closed with `WM_CLOSE`. Interactive navigation was therefore not possible in session 2.

The three captures below are `640x480` client crops (`(8,31,648,511)`) of full-window `656x519` frames saved during the verified session-1 run under the same recipe and save state. Source frames were still present in `C:\Users\Lemis\AppData\Local\Temp\opencode`. No scaling was applied.

## Captured files

| File | Size | SHA-256 | Source frame | State |
|---|---:|---|---|---|
| `captures/original/dialogue-ferryman.png` | 640x480 | `AF068BCE259473431CD0062FA3DE3FE2F6D2BAA9566CBB4338ED11BEAC0C54D7` | `wait-0.png` (session-1 foreground screen grab) | Area `eriv`, loaded from `save-1` via Load Game. The loading screen `The Eastern River` finished at `ER_JETTY`. First ferryman dialogue state after load: portrait top-right, yellow subtitle `Right. I've marked your map with where the inn and the road to your uncle's cabin.`, black letterbox bars, star cursor over the text. No choice buttons are visible in this state. |
| `captures/original/load-game.png` | 640x480 | `92FB60FE7076D4A07B75715E90C16911F62CE4B9F7355C3D50760BAA26DCD911` | `r2-load2.png` (session-1 `PrintWindow` of the DDrawCompat presentation window) | `Load Game` panel from the main menu, before any slot click. Five rows are visible: `1` Level 12, `12` Level 12, `13` Level 12, `14` Level 13, and `oldest` Level 1, with dates. Star cursor rests over the third row. No row is selected or loaded in this frame. |
| `captures/original/hud-static.png` | 640x480 | `0336E6DD778F71EBD54EF1FC5C69207B8A12F2E336397B7E0B121C080B14E5CD` | `dlg-17.png` (session-1 foreground screen grab) | Normal gameplay view in `eriv` after the arrival ferryman dialogue ended. No dialogue portrait, subtitle, or letterbox. Right action panel shows `CUT`, `CUT LOW`, and `COMBO` rows. Bottom HUD shows compass, portrait, red health bar, blue bar, and orbs. Snow and character ticks differ from `map-eriv.png`. |

Frame totals: `dialogue-ferryman.png` 170,170 bytes; `load-game.png` 133,271 bytes; `hud-static.png` 256,118 bytes. All three decode as `640x480` RGB PNG.

## Skipped or not captured

- `options-menu.png`: not captured. Session 2 could not navigate the main menu while the desktop was locked. From the main menu layout, the `Options` button center is near window `(328,273)`. Capture it by launching fresh, focusing the window, sending relative `SendInput` mouse moves `(+320,+242)` from the starting cursor position, and left-clicking.
- `inventory-open.png`: not captured. The manual lists `I` for Inventory Screen, `C` for Character Screen, `M` for Combo Screen, `J` for Journal Screen, `F5` for Save Game Screen, `F6` for Load Game Screen, `ESC` for Options Screen, and `SPACE` for Back to Game. HUD button clicking was not tried after the lock blocker.
- `journal-open.png`: not captured for the same reason. Manual shortcut is `J`.
- `combat-basic.png`: skipped. Optional capture and no interactive gameplay was available after the lock blocker.
- `tpalace-preview.png`: skipped. The shipped save is in `eriv`, and reaching `tpalace` would require a new game and extended play.

## Restore status

All modified files were restored to baseline. No game process remains.

| File | Bytes | SHA-256 |
|---|---:|---|
| `%APPDATA%\GOG\SoulBringer\Config.ini` | 20 | `31FF0B3EDF850D58491970F86A0CF0E8E29C48DD5392B3B1EAD2C57D0F6DF87C` |
| `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini` | 70 | `913E792DE573764DD738FE4F9F5BD97A49F2883DE258D554B02E7E005717A63B` |
| `flags.dat` | 155 | `4F8943EF581447C9E856137F38D1983B4B01ABEBC9812137B7CB8ACA06E98278` |
| `DDrawCompat-SoulbringeVCnoeax.ini` | 45 | `981C01980D160D19B74D0E76C1526562DD616919C6EF66D78508BB5530DDF4F6` |
| `data\soul.opt` | 32 | `0590571D422949AF611E80B8FD30ADBED5565262E750CADB32E2F9638DCA5D1C` |
| `data\save.dat` | 680 | `0DE242D40923A102387184AF121A39EAA245DC6A14E1002D196ED24771C02E35` |
| `data\save\save-1\s_main.sav` | 249467 | `61B70AE23D213456250B15136E5DD5CE48E44C823675F0B85B8CE3B4DD777CF6` |
| `data\save\save-1\s_ai.sav` | 256318 | `6CC4EF36483A6DF736B4D5203065C5C2BE13D0239F56CDF972BCEE499934576B` |
| `data\save\save-1\s_script.sav` | 112050 | `8AD146F5319A6A2320317D914C46B5BE993C2CD9F50AFB88C73A3142ADC7BC98` |

- `data\save\save.dat` was removed; it did not exist before the test.
- Temporary copies were removed from `save-2` and `save0` through `save6`. Only `save-1` contains files.
- Backup files: `C:\Users\Lemis\AppData\Local\Temp\opencode\soulbringer-backup-20261217-session2`.
- No code, parity manifest, or capture from another session was changed.
