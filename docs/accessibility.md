# Accessibility assessment

Assessed against the desktop shell (`crates/mneme-desktop`). Each row states
what is implemented and verified today, how it is gated, and what remains open.

| Area | State | Evidence | Gap |
| --- | --- | --- | --- |
| Semantic accessibility tree | Implemented and gated. `mneme_desktop::shell::accessibility` projects an AccessKit-aligned semantic tree (`AccessibilityTree`, `NodeId`, `Role`, `NodeState`, `LivePoliteness`, `TreeUpdate`, `AccessKitBridge`) from live desktop shell state across every primary region (Banner header, Navigation sidebar, Editor and rendered note view, Inbox proposals/conflicts, Research, Graph and Cluster Explorer, Epistemics time-travel, Memory/Engine, Context inspector including Direction and Media/Voice/Capture, and modal dialogs). | `crates/mneme-desktop/tests/accessibility_tree.rs`, `validate_tree`, and `mneme-desktop --audit-accessibility <DIR>`. | Native OS screen-reader bridging is not yet active (see Screen readers below). |
| Screen readers (OS bridge) | Not yet bridged to OS assistive technology. The pinned Iced fork (`ibaryshnikov/iced` at `1296490`, patched at `brittonr/iced@92cf9ec`) and pinned `brittonr/rats` (`iced_widgets::semantics::NATIVE_ACCESSIBILITY == NativeAccessibility::Unsupported`) expose no native AccessKit / AT-SPI / NSAccessibility / UIA adapter, so VoiceOver, Orca, and NVDA do not yet receive the projected tree from the window. | `NativeBridgeStatus::current()` records `is_native_supported = false` and carries `iced_widgets::semantics::LIMITATION`; verified by `accesskit_tree_update_and_incremental_diff_bridge_cleanly`. | Requires upstream `accesskit` crate / platform adapter support in `brittonr/rats` and `ibaryshnikov/iced` (`brittonr/iced`) to consume `AccessKitBridge::apply_update(TreeUpdate)` and push updates to AT-SPI (Linux), NSAccessibility (macOS), and UI Automation (Windows). Until that upstream seam lands, the `mneme` CLI and MCP server remain the screen-reader-accessible interfaces to the same workspace. |
| Keyboard focus traversal | Implemented and gated across interactive controls. Deterministic `Tab` / `Shift+Tab` traversal walks header actions, sidebar navigation/tabs/notes/bookmarks, active main pane controls (editor toolbar, Inbox proposal actions, Research, Graph scopes, Epistemics, Memory/Engine), all Context tabs (including Direction and Media), and traps focus inside open modal dialogs (Command Palette, Quick Switcher, Export, Onboarding). `Enter` and `Space` activate focused non-text controls; `Ctrl+K` (palette), `Ctrl+O` (switcher), `Ctrl+Tab` (text fields), and existing shortcuts remain intact, and `Tab` stays free inside the focused source editor. | `keyboard_tab_shift_tab_enter_and_space_traverse_and_activate_controls` in `crates/mneme-desktop/tests/accessibility_tree.rs`, plus `keyboard_shortcuts_cover_tabs_notes_commit_and_cancel` and `board_moves_and_property_removal_run_from_the_palette`. | Native Iced button widgets still do not participate in winit/Iced internal tab focus; Mneme's shell focus controller (`accessibility::FocusControl`) tracks and activates them deterministically and reflects `focused_node_id` / `is_focused` in the semantic tree. |
| Live announcements | Implemented and gated. Status updates, focus changes, and background progress project as `Role::Status` with `LivePoliteness::Polite`; errors, denials, refusals, recovery notices, and unavailable-document states project as `Role::Alert` with `LivePoliteness::Assertive`, with a bounded announcement log kept on shell state. | `live_status_and_error_banners_emit_polite_and_assertive_announcements` and `validate_tree` live-region checks in `crates/mneme-desktop/tests/accessibility_tree.rs`. | Delivery of live-region events to OS screen readers depends on the upstream AccessKit platform bridge. |
| Contrast | Every text color reaches 4.5:1 (WCAG 2.2 AA) on canvas, cards, raised surfaces, and badge fills in both themes. Focus rings (`text_input_style(Focused)`, `editor_style(Focused)`, `focus_ring_color`), active selection borders (`selectable(Selected::Yes)`), popovers, quote rules, and primary/danger interactive fills are gated at >= 3.0:1 (WCAG 2.2 AA non-text contrast) against canvas, card, raised, and input surfaces in both themes. | `token_self_check` (4.5:1 text) and `audit_contrast` / `wcag_contrast_audit_verifies_text_and_non_text_focus_ring_thresholds` (3:1 focus rings & active boundaries) in `crates/mneme-desktop/tests/accessibility_tree.rs`. | Subtle resting card and unfocused input hairline dividers (`border_color`, `input_border_color`) remain low-contrast decorative dividers (< 3:1) and are not claimed as 3:1 boundaries. |
| Size | The interface zooms from 80% to 200% (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`, or the palette) and follows the system scale factor. Zooming in stops where the window would no longer hold the narrowest layout. Zoom, theme, and sidebar mode are remembered between runs. | `ui/reach` case `zoom-steps-within-the-window`, `ui/remember`, and `the_window_remembers_zoom_theme_and_sidebar_between_runs`. | Small labels are 10 and 11 logical pixels at 100%. |
| Color alone | Meaning never rides on color alone: compared lines carry `-` and `+`, badges carry words, and the selected note and tab carry `▸`. | Reviewed in the running window. | None known. |
| Motion | The shell has no animated transitions. | Reviewed in the running window. | None known. |
| Text input | Input-method composition reaches the editor through winit's input-method events. | The fork converts winit `Ime` events. | Not tried with a CJK input method. |

## Verification gate

Run the automated accessibility verification suite headlessly without a display server:

```sh
cargo test --locked -p mneme-desktop --test accessibility_tree
mneme-desktop --audit-accessibility /path/to/workspace
```

The validator (`mneme_desktop::shell::accessibility::validate_tree`) fails on:

- Any interactive control (`Button`, `TextInput`, `Tab`, `CheckBox`, `Link`, or actionable `ListItem`) missing a non-empty accessible name.
- Any landmark (`Banner`, `Navigation`, `Main`, `Complementary`, `Region`) missing a semantic role or label, or any missing primary shell landmark.
- Broken parent/child references, cycles, unreachable nodes, duplicate `NodeId` values, or `focused_node_id` pointing to a missing, disabled, or non-focusable node.
- Live `Status` or `Alert` regions missing required `LivePoliteness` (`Polite` / `Assertive`) or announcement text.

## Upstream toolkit seam for native OS screen readers

`mneme-desktop` deliberately models `AccessibilityTree` and `TreeUpdate` 1:1 on
AccessKit's schema and exposes `AccessKitBridge::apply_update(TreeUpdate)`.
Once `ibaryshnikov/iced` (`brittonr/iced`) and `brittonr/rats` adopt the
`accesskit` crate and wire `accesskit_winit` into the window event loop (see
`docs/rats-integration.md` and `iced_widgets::semantics::REVISIT_TRIGGER`),
connecting native AT-SPI (Linux), NSAccessibility (macOS), and UIA (Windows)
screen readers is a thin 1:1 conversion adapter implementing `AccessKitBridge`
with no redesign of Mneme's desktop semantic projection.

### Verified upstream patch seam (2026-12-10)

Read-only inspection of the pinned `brittonr/iced@92cf9ec9` checkout and
`brittonr/rats` (`6be26efd` pinned / `3445a1f` `main`) confirms the exact
minimal patch points required to flip `NativeBridgeStatus::current().is_native_supported`
to `true`:

1. **`brittonr/iced` (`92cf9ec9`, `iced-rs/winit@05b8ff17` = `winit 0.30.8` with `rwh_06`):**
   - `winit/Cargo.toml`: add optional `accesskit` and `accesskit_winit` dependencies behind an `accesskit` feature aligned to the fork's `winit` crate.
   - `winit/src/window.rs` (`Window<P, C>`): attach `accesskit: Option<accesskit_winit::Adapter>` per managed window.
   - `winit/src/lib.rs` (`run_instance`, before `window.raw.set_visible(true)` at line 662): instantiate `accesskit_winit::Adapter::with_event_loop_proxy(event_loop, &window.raw, proxy)` while the window is still invisible (required by `accesskit_winit` on Linux/macOS/Windows), then call `set_visible(true)`.
   - `winit/src/lib.rs` (`window_event` at line 1030): forward `&window_event` into `adapter.process_event(&window.raw, &window_event)` alongside `window.state.update(...)`.
   - `winit/src/lib.rs` (`user_event` at line 230): handle `accesskit_winit::Event` (`InitialTreeRequested`, `ActionRequested`, `AccessibilityDeactivated`) and expose an `iced_runtime::window::Action` that pushes `accesskit::TreeUpdate` into `adapter.update_if_active(...)`.
2. **`brittonr/rats` (`6be26efd`):**
   - `iced/crates/iced-widgets/src/semantics.rs` (lines 22–35): add `NativeAccessibility::Supported` and a typed bridge sink forwarding `accesskit::TreeUpdate` once the pinned Iced exposes the action.
   - `crates/rats-verify/src/renderer/parity/iced_accessibility.rs` (lines 21–24): update `ICED_NATIVE_ACCESSIBILITY_CAPABILITY` parity tracking when the upstream Iced release lands.
3. **`mneme-desktop`:**
   - `crates/mneme-desktop/src/shell/desktop/accessibility/schema.rs` (lines 189–198, 304): implement the 1:1 converter from `mneme_desktop::shell::accessibility::TreeUpdate` to `accesskit::TreeUpdate` inside `AccessKitBridge::apply_update` and update `NativeBridgeStatus::current()`.

## Order of work

1. Palette commands for pointer-only actions: done in
   [add-keyboard-access](../openspec/changes/archive/2026-11-15-add-keyboard-access/proposal.md).
2. Remembering zoom and theme between runs: done in the same change.
3. Semantic AccessKit-aligned tree projection, deterministic keyboard focus
   traversal, live announcements, automated tree validator, and 3:1 focus-ring
   contrast gate: done in `crates/mneme-desktop/src/shell/desktop/accessibility.rs`
   and `crates/mneme-desktop/tests/accessibility_tree.rs`.
4. Native OS AT-SPI / NSAccessibility / UIA bridge once `brittonr/rats` and
   the pinned Iced fork integrate `accesskit` / `accesskit_winit`
   ([#43](https://github.com/OnixResearch/mneme/issues/43)).
