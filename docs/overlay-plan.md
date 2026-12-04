# In-game overlay: where it stands (Suggestion #134)

**Status: in development, limited for now.** Suggestion #134 (Itachiasse) asked for Steam-like invites
and a toggleable overlay for chat without Alt+Tab. On `r1129-desktop` (Kryoto Desktop Preview), the parts
that need nothing inside a game are already done:

- **Invite to play.** From a game's menu, invite a friend. They get the invite card in chat, with Join,
  and with the Steam lobby when Kryoto Online has one.
- **Ask to join.** In a friend's menu while that friend is playing.
- **Achievements and messages while playing.** These arrive as Windows notifications.

This branch is for the rest.

## The app's rule

Kryoto never injects code into a game and never draws inside one. An unsigned DLL injected into a game
process, or a hook in its graphics calls, is what antivirus software and anti-cheat systems flag. The
owner tried DLL injection in November 2026. It worked in most games, but it misbehaved in fullscreen and
failed in some games, so it was not reliable. Shipping an injected overlay needs the "Microsoft licence":
code signing that Windows, antivirus and anti-cheat vendors trust.

## Step 1: a companion panel, safe now (not built yet)

A small Kryoto window that stays above other windows and holds chat, friends, notifications and
achievement pop-ups.

- **Hotkey.** A global hotkey shows and hides it while a game runs. This reuses the screenshot hotkey's
  keyboard hook (`src-tauri/src/screenshots`).
- **Window.** It reuses the window code of the pet and the menu view (`pet.rs`, `menus.rs`): no frame,
  always on top, not in the taskbar.
- **Where it can appear.** Only over games in windowed or borderless mode. Windows never draws another
  window over a game in exclusive fullscreen, and the panel says so plainly the first time.
- **Setting.** Off by default, in Settings > Running games.
- **What it cannot do.** It cannot take a controller's input inside the game, and it takes the keyboard
  while it is open: Esc or the hotkey gives the keyboard back.

**First-time notice** (owner, 2026-12-04). The first time the panel is turned on or shown, a short
notice appears once, with Got it. The same line stays in Settings beside the switch:

> The companion panel works over games in borderless or windowed mode. It cannot appear over a game in
> exclusive fullscreen: switch the game to Borderless (or Windowed) in its own display settings.
> Ctrl+Shift+Tab shows and hides it.

(Pick the hotkey so it clashes with neither Steam's Shift+Tab nor the screenshot key F12. It can be
changed in Settings.)

Work involved: the window and its page, which reuse the friends and chat components; the hotkey; and
focus handling, so that showing the panel does not minimize a borderless game. Some games minimize when
they lose focus, so the panel must open without taking focus where Windows allows it
(WS_EX_NOACTIVATE). It also needs the Linux matrix on X11 and Wayland, where an always-on-top window is
up to the window manager.

## Step 2: a true in-game overlay (needs decisions and money)

- **How it would draw.** One of two ways:
  - A graphics-layer hook: Direct3D 9, 11 and 12, Vulkan and OpenGL present hooks, like Steam's and
    Discord's.
  - An injected DLL that draws in the game's swap chain.
- **Trust.** A signed injector and DLLs, with an EV code-signing certificate or Microsoft Trusted
  Signing, so Windows SmartScreen and antivirus software trust them.
- **Anti-cheat.** Being allowed by anti-cheat vendors (EasyAntiCheat, BattlEye, Vanguard). Without that,
  a game protected by them can ban or refuse to start with the overlay loaded. Steam's and Discord's
  overlays are allowed. A new overlay is not.
- **Existing piece.** For games running on the Steam emulator there is gbe_fork's own experimental
  overlay. It is not turned on because it crashes some games (memory note `kryoto-achievements.md`).
- **Testing.** A matrix of graphics APIs and of fullscreen, borderless and windowed modes.

Until step 2 is decided, the companion panel is the honest version: chat and notices next to the game,
not inside it.

## What was looked for before starting this branch (2026-12-04)

No earlier overlay branch was found:

- every branch on GitHub and in the local clones of kryoto-desktop, padmap, online, messaging and gateway;
- the stashes, and the 7 dangling commits in the Desktop clone;
- the worktrees under `D:/kryo-run`;
- the `desktop-dirty-2026-11-09` patch;
- the handoff notes.

The only "overlay" code is Linux's menu-overlay window (`linux_overlay.rs`). The owner's attempt lives
only in his Discord messages of 2026-11-21 and 2026-11-22 in #support-chat.
