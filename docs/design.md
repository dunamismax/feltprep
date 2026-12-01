# FeltPrep Visual Design System

FeltPrep's interface uses a high-contrast dark-studio poker aesthetic designed for long study sessions, instant visual parsing of mixed frequencies, and strict security hygiene (`D-4`, `D-10`).

## Core principles

1. **Zero external CDNs:** System sans and monospace font stacks only (`--font-sans`, `--font-mono`). Zero remote fonts, trackers, or third-party assets.
2. **Tabular numerals everywhere:** Every frequency, EV, equity, EQR, pot, stack, exploitability, and timer readout applies `.num` (`font-variant-numeric: tabular-nums`) so numbers never jitter horizontally.
3. **WCAG 2.2 AA verified in unit and E2E tests:** Every foreground/background token pair in `web/src/styles/theme.css` is programmatically verified in `web/src/styles/theme.spec.ts` (`>= 4.5:1` for text, `>= 3.0:1` for UI boundaries and focus indicators), and live routes are audited via `@axe-core/playwright`. Dimmed/muted text always uses verified ink tokens (`--color-ink-muted` `#8a9ab0`), never raw `opacity` hacks.
4. **Strict CSP (zero inline scripts or styles):** `pnpm build` runs `web/scripts/externalize-boot.js` followed by `web/scripts/check-inline-code.js` to enforce zero inline `<script>`, zero inline `<style>`, zero `style="..."` attributes, and zero inline `on*` event handlers across built HTML and `.svelte` templates.
5. **Motion discipline:** Zero looping `transform` animations (protects click/touch stability and Playwright hit-testing). `@media (prefers-reduced-motion: reduce)` collapses transitions.

## Dark-studio color tokens (`web/src/styles/theme.css`)

| Role | Token | Hex |
| --- | --- | --- |
| Canvas | `--color-canvas` | `#0b0e12` |
| Panel surface | `--color-surface` | `#12171f` |
| Elevated surface | `--color-elevated` | `#19212c` |
| Empty 13×13 cell | `--color-grid-empty` | `#10141b` |
| Primary ink | `--color-ink-primary` | `#f3f5f8` |
| Secondary ink | `--color-ink-secondary` | `#b6c2d2` |
| Muted ink (AA verified) | `--color-ink-muted` | `#8a9ab0` |
| Studio emerald accent | `--color-accent` | `#10b981` |
| Focus ring mint | `--color-border-focus` | `#6ee7b7` |
| Positive EV | `--color-ev-positive` | `#4ade80` |
| Negative EV | `--color-ev-negative` | `#f87171` |

### Action palette

| Action | Background token | Hex | Ink hex |
| --- | --- | --- | --- |
| Fold | `--color-action-fold` | `#334e6e` | `#f0f6fc` |
| Check | `--color-action-check` | `#196b42` | `#f2fcf6` |
| Call | `--color-action-call` | `#1d6f5c` | `#f0fdf9` |
| Bet (small/medium) | `--color-action-bet-1` | `#9c4a08` | `#fffaf0` |
| Bet (large/pot) | `--color-action-bet-2` | `#b41d1d` | `#fff5f5` |
| Raise | `--color-action-raise` | `#7e1c87` | `#fdf4ff` |
| All-in | `--color-action-allin` | `#981539` | `#fff1f2` |

## 4-color code-drawn SVG playing cards

Generated deterministically by `web/scripts/art/generate.mjs` (`pnpm art`) into `web/static/art/cards/{2..A}{c,d,h,s}.svg` plus `back.svg`, and studio vector icons in `web/static/art/icons/*.svg`. Never edit generated SVGs by hand.

- Card face: warm ivory `#fffdf7`, border `#d6cfc2`
- Spades (`s`): `#1a1d22` (16.5:1 on `#fffdf7`)
- Hearts (`h`): `#b4231b` (6.2:1 on `#fffdf7`)
- Diamonds (`d`): `#1a58ad` (6.8:1 on `#fffdf7`)
- Clubs (`c`): `#19703a` (5.9:1 on `#fffdf7`)

## 13×13 strategy grid rendering rules

Dynamic stacked action-frequency bars in the 13×13 strategy matrix MUST be rendered using SVG `<rect x="..." width="..." fill="...">` geometry (or Canvas), never `style="width: ...%"`. SVG presentation attributes are not inline CSS styles, keeping `style-src 'self'` 100% strict while delivering razor-sharp pixel geometry at every zoom level.

## Planned keyboard study shortcuts (Phases 2–3)

- `1`–`9`: step into action index at the active decision node
- `Backspace` / `Esc`: step up one node in the action breadcrumb
- `←` / `→`: step across 52-card runouts in the Runout Explorer
- `↑` / `↓`: step across individual suit combos in the Combo Inspector
- `S` / `E` / `R` / `Q`: switch 13×13 grid overlay (Strategy / EV / EV Loss / Equity & EQR)
- `Space`: switch active viewer range (OOP / IP)
