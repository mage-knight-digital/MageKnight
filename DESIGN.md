---
name: Mage Knight Client
description: A table at which you play a board game. Flat slate ground, game art at full brightness, plates in the corners, and the card itself as the control.
colors:
  table-ground: "#243049"
  table-lit: "#364763"
  table-deep: "#1b2438"
  table-line: "#7d8ba3"
  night-ground: "#1c2547"
  night-lit: "#2d3966"
  night-deep: "#131a36"
  night-line: "#7683b4"
  text-primary: "#f6f4d6"
  text-secondary: "#dfe2d6"
  text-muted: "#c8d0d6"
  text-faint: "#a3afc0"
  accent-sun: "#efc337"
  accent-ink: "#1b2438"
  alert-bg: "#7a2a31"
  alert-text: "#fff1e6"
typography:
  title:
    fontFamily: "IM Fell English SC, Spectral, Georgia, serif"
    fontWeight: 400
    lineHeight: 1.1
  ui:
    fontFamily: "Spectral, Georgia, Times New Roman, serif"
    fontSize: "1rem"
    fontWeight: 500
    lineHeight: 1.4
rounded:
  xs: "2px"
  sm: "3px"
  md: "4px"
spacing:
  xs: "0.25rem"
  sm: "0.5rem"
  md: "1rem"
  lg: "1.5rem"
  xl: "2rem"
---

# Design System: Mage Knight Client

## Overview

**North star: you are sitting at a table, not looking at a page.**

The map, cards, units, tokens and dice are the interface. They are shown whole, at full brightness, on a flat slate ground that stays out of their way. What isn't a game piece is a plate: a flat, square-cut panel that holds the numbers and the next move.

PRODUCT.md asks for clarity before spectacle. Here that means a player can always see three things without opening anything: what they have, what they've played, and what they can do next.

The menu and setup screens share the same tokens and type.

## The table

```
 Day, round ─┐      Where you are       ┌─ Source
             │    in a fight, or what   │
             │     the map is asking    │
             │                          │
             │           Map            │
             │                          │
             │   Cards you've played    │
 Your mat ───┤        Your hand         ├─── This turn
```

- **Round board** (top left): time of day, round, players, keys.
- **Source** (top right): the dice. They show what is there. Mana is paid from the card you're playing.
- **Your mat** (bottom left): hero, armor, fame, crystals, skills, tactic. Its tabs switch what lies in front of you: hand, units, offers, and the tactics while you choose one.
- **This turn** (bottom right): the tally, moves that need no card, decks, undo, and the seal that ends the turn.
- **The middle** belongs to the map and your cards. Nothing covers it unless the rules ask a question.

The corner plates are sized in `--table-unit`, so they keep their proportions at any window size. `utils/tableLayout.ts` tells Pixi the same measures: change both together.

## How things behave

**The card is the control.** Pick a card up and it rises to reading size. Press the effect printed on it to play it, its powered effect with the mana offered beneath, or the small sideways card next to it. There are no menus for playing cards.

**Played cards stay in view.** They lie in front of you until the turn ends: sideways ones sideways, powered ones with a gem in the color paid.

**One way to be asked.** When the rules need an answer, `TableQuestion` holds it. `ChoicePlates` asks in words, `PiecePicker` asks with the pieces themselves. Don't build another kind of pop-up. A question holds the keyboard until it is answered.

**Don't ask what isn't a choice.** Two dice of the same color are one way to pay.

**Say why not.** Something that can't be done now stays visible and gives its reason in a few words.

**The engine is canonical.** Every control comes from a legal action. Skill token wording is generated from the engine (`rust/generated/skillDescriptions.ts` via `mk-ts-gen`), and the client only shortens the engine's wording (`answerWords.ts`, `narrateRustEvent.ts`).

## Colors

- **Slate** (`--table-ground`, `--table-deep`, `--table-lit`, `--table-line`): the ground, plates, buttons and edges. Sampled from the day board. At night the same names turn indigo through `data-time-of-day`, so never write the hex values.
- **Cream** (`--text-*`): all text. Keep WCAG AA, down to `--text-faint`.
- **Sun** (`--accent`): the thing to press next, and fame. Nothing else. If two things on screen are gold, one of them is wrong.
- **Alert** (`--alert-bg`): something went wrong, or hurts.
- **Mana and stat colors** (`--mana-*`, `--stat-*`): only for what they stand for.

## Typography

- **IM Fell English SC** (`--font-title`) for names and questions: hero, card, phase, "Choose a tactic for the night".
- **Spectral** (`--font-ui`) for everything else.
- Sentence case, plain verbs. No all-caps labels, no tracking, no monospace in play.
- No `→`, `·` or `—` to glue labels together. Write the sentence.

## Shape and depth

- Corners are cut like cards: 2 to 4px. Round is for tokens and dice.
- Hexagonal pieces share the map's outline (`--hex-clip`).
- Shadows say that a piece rests on the table (`--elev-*`). No glow, blur or gradient washes.
- Focus is a 2px gold or cream ring. Put it inside the element where a scrolling list would cut it off.

## Motion

Motion shows what a press did: a card rises, flies to its place, or falls back. Plates arrive once, when the game starts. Everything follows `prefers-reduced-motion`.

## Layers

| z-index | What |
|---|---|
| 150 | Pixi canvas in a fight |
| 155 | Offers |
| 158 | Units, tactics |
| 160 | Corner plates, phase track, Source, map prompt |
| 400 | Raised card, questions |
| 900 | Game over |
| 1000 | Site list, key help |
| 2000 | Enemy detail |

## Don't

- Don't dim or tint game art to make text readable. Put the text on a plate.
- Don't use emoji or stock icons. Use the game's art, or `TableGlyph`.
- Don't put a game piece in a rounded card with a soft shadow. It already is a card.
- Don't invent a panel style for one feature.
- Don't add heavy fantasy ornament or bombast. The art carries the mood.
