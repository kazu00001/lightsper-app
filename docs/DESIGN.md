# Lightsper design principles

Read this before you touch anything the user sees. The values live in
[`src/shared/theme.css`](../src/shared/theme.css), which is the source of truth;
this page says how to use them and what the owner has already ruled out.

## The look

**Matte black, one turquoise light.** Surfaces are neutral, quiet and solid, like
good hardware. The turquoise light marks the one thing that matters right now: the
main action, the selection, or the tool that is working. If two things on a screen
are lit, one of them is wrong.

## Ruled out by the owner

Each of these was tried and rejected. Do not bring them back in a new shape.

| Never | Instead |
| --- | --- |
| Coloured status dots, also inside pills, menus and logos | A word, an icon, or light on the edge of the thing itself |
| Flicker, or motion that restarts in a loop | One continuous movement. Smooth live signals: about 90 ms up, 500 ms down |
| Amber or brown surfaces | Neutral grays. Amber only as a small accent |
| A bottom bar that changes with the hovered item | Nothing. Show the shortcut on the item |
| An indicator that stays on screen when idle | It disappears |
| Generic, template-looking screens | Something made for this tool |

When the owner dislikes something, change only what they point at first.

## Rules

**Colour.** Use the tokens, never a literal colour. Turquoise is the light, red is
recording or danger, green is done. For turquoise text use `--accent-text`, which
stays readable in light mode.

**Components.** Look in `src/shared/ui` before you build a control. Extend it there
when several windows need the change.

**Motion.** Animate `transform` and `opacity` only. Use the duration and easing
tokens. Things enter in 180 ms, leave in 130 ms and never delay the user. Nothing
animates while its window is hidden.

**Shortcuts.** Show them as keycaps, with the user's own keys and not the defaults.

**Words.** Rioplatense Spanish with voseo, sentence case, plain verbs. A button says
what it does ("Guardar tramo"). An error says what happened and what to do:
"No se pudo guardar el video. Probá de nuevo."

## States every screen handles

- Dark and light mode, and a custom background image in Settings.
- Low power ("Liviano") and the Windows setting for less motion: the screen makes
  sense while standing still.
- Empty, loading, error and very long text.
- Keyboard only: visible focus, arrows inside groups, Esc closes.

## Check your work

Use the `verify` skill and look at a screenshot in dark and in light.
`scripts/design-rules.test.mjs` pins part of this page. When a rule can be tested,
add it there.
