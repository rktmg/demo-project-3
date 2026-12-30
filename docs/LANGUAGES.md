# Interface languages

## What exists today
**English only.** No translation exists anywhere in the project's resources, and none was invented. The Settings > General
"Language" selector lists English plus every language pack it finds; with no pack it offers English alone and says so.

## How a language is added (no program change, no restart)
1. Create `<settings folder>/languages/<code>.lang` (UTF-8). The file name stem must equal the code inside.
2. Content, one entry per line, columns separated by a TAB:

```
# comment
@code<TAB>xx
@name<TAB>Name of the language, written in that language
English text<TAB>Translated text
```

`\n`, `\t` and `\\` are escapes in both columns. The English text is the key, so text that is not listed stays English.
3. Open Settings > General > Language and choose it. The choice is saved in `dashboard-preferences.json` (`language`) and
applied at once and at the next start. A pack that cannot be read or has no `@code` / `@name` is ignored and the selector
falls back to English.

## How it works
- `crates/yamaar-ui/src/i18n.rs`: `parse_pack`, `discover`, `load`, `set_active`, `tr`. The active language is a process-wide
  setting.
- Every drawn text goes through `lcd::draw_text`, which translates it and, when the translation is wider than the space,
  shrinks it to 70 % and then ends it with "...". English drawing is unchanged (a test compares pixels).
- Text that is built from numbers or names ("Channel 5", a file name) is translated only when a pack lists that exact text.
- Verification: `crates/yamaar-gui-tests/tests/language_shell.rs` uses a made-up pack with code `zz` that is NOT shipped. It
  proves loading, switching, persistence, fallback and layout, not the quality of any real translation.
