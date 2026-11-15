# Tasks: add-keys-and-spelling

## 1. Notes core

- [x] 1.1 Parse bounded UTF-8 Hunspell short-flag PFX/SFX dictionaries and
  expand supported rules; verify with the synthetic dictionary tests.
- [x] 1.2 Scan source spelling spans, skip code, links and URLs, rank bounded
  corrections, and parse Vim sequences; verify with core unit tests.

## 2. Desktop

- [x] 2.1 Discover host dictionaries and keep spelling mode and user words in
  the per-vault settings store; verify corrections, add-to-list and no-dict
  refusal through shell tests.
- [x] 2.2 Apply Vim actions to source and rendered-part editors, persist the
  mode, and expose its status; verify counted movement, line edits and Escape.
- [x] 2.3 Load validated shortcut overrides from `window.json`, report
  conflicts, retain built-ins and show the effective chord legend; verify the
  settings round trip and keymap behavior.
- [x] 2.4 Visually inspect misspelling highlighting and corrections, Vim mode
  and a remapped shortcut on display `:88`.

## 3. Acceptance and records

- [x] 3.1 Register `ui/keys`, all five required cases and the
  `keys-and-spelling` capability; verify strict acceptance.
- [x] 3.2 Validate this OpenSpec change and run the required package, Octet and
  npm checks.
