# Tasks: add-plugin-host

## 1. Host

- [x] 1.1 Choose and pin a WebAssembly runtime with fuel and memory limits that bound a call's time and space; verify a looping, allocating and trapping plugin is stopped and reported. Evidence: wasmi pinned at `=2.0.0` with `auto-dispatch`, so unoptimized builds use the loop dispatcher; `a_looping_growing_or_trapping_plugin_is_stopped_and_reported` and the `ui/plugins` case `limits-stop-a-plugin` stop a looping plugin on fuel, a growing and an oversized one on memory, and a trapping one with its trap.
- [x] 1.2 Define the host interface and manifest with the capabilities of the design; verify a plugin cannot reach anything it was not granted. Evidence: `a_refused_read_cannot_tell_a_missing_note_from_a_hidden_one`, `a_module_that_imports_anything_but_the_host_is_not_loaded`, `a_manifest_lists_its_capabilities_in_order_and_ties_extensions_to_them`, `an_answer_carries_only_what_its_call_and_grant_allow`, and the `ui/plugins` case `a-refused-read-learns-nothing`.

## 2. Extension points

- [x] 2.1 Run palette commands, view layouts and importers from granted plugins off the UI thread; verify over a real vault. Evidence: under Xvfb over a folder vault the palette ran a granted command, a `layout: plugin` view showed the plugin's table and link, and an import listed its note for review and created `Seeds/Beans.md` only after "Create these notes"; a module importing WASI was listed as not loaded; the `ui/plugins` cases `a-layout-returns-markdown` and `an-import-waits-for-confirmation`.
- [x] 2.2 Deliver plugin changes as Inbox proposals with the plugin's provenance; verify nothing commits without the reader. Evidence: `a_plugin_edit_waits_in_the_inbox_until_accepted_and_changed_code_asks_again` and the `ui/plugins` case `an-edit-waits-until-the-reader-accepts`, which also refuses an edit proposed against an older source; under Xvfb the Inbox showed the plugin's edit with its changed lines and Accept committed it.

## 3. Acceptance and records

- [x] 3.1 Register an acceptance suite for grants, limits and proposals; verify strict acceptance passes. Evidence: `ui/plugins` with six cases, required for the `plugin-host` capability, including `changed-code-asks-again`; strict acceptance passed.
- [x] 3.2 Move the change from the optional inventory to the plan, update the documents and archive it with its baseline. Evidence: archived on 2026-11-15 with the baseline `openspec/specs/plugin-host/spec.md` and removed from `docs/experiments.json`; `npm run check` passes.
