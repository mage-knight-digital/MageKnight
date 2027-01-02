# Mage Knight Documentation

This folder holds product, rules, and implementation notes for the Mage Knight board game implementation.

## Structure

```
docs/
├── design/                   # Design notes and effect specs
├── plans/                    # Proposed approaches and explorations
├── reference/                # Card text references and data sources
├── rules/                    # Rulebook and rules references
├── tickets/                  # Implementation tickets and tasks
├── rendering-architecture-analysis.md
└── README.md
```

## Index

### Rules
- `rules/rulebook.md` - Consolidated Mage Knight rules reference

### Reference
- `reference/basic-actions.md` - Basic action card effects
- `reference/advanced-actions.md` - Advanced action card effects
- `reference/spells.md` - Spell card effects
- `reference/artifacts.md` - Artifact effects
- `reference/skills.md` - Skill tokens
- `reference/tactics.md` - Tactic cards
- `reference/units.md` - Unit cards
- `reference/enemy-abilities.md` - Enemy abilities
- `reference/faction-tokens.md` - Shades of Tezla faction token lifecycle & enemy factions
- `reference/sites.md` - Sites and interactions
- `reference/volkare.md` - Lost Legion General Volkare Clix Base army composition & lifecycle

### Design

#### Current (Rust engine)
- `design/adding-new-card-effects.md` - How to add card effects in `packages/engine-rs/`

#### Historical (TS-era — paths refer to the deleted TypeScript engine)
These documents retain useful rules/design context, but their file paths (`packages/core`, `packages/server`, `shared/src/types/validActions.ts`) predate the Rust migration (commit `8523a94d`). Use `packages/engine-rs/` as the source of truth:
- `design/enemy-targeting-effects.md` - Enemy targeting rules (historical TS paths)
- `design/mana-draw-powered-effect.md` - Multi-step powered effects (historical TS paths)
- `design/tactic-effects-design.md` - Tactic effects (historical TS paths)
- `design/incremental-combat-allocation.md` - Combat allocation design (historical TS paths)
- `design/concentration-card-boost.md` - Concentration boost effect (historical TS paths)
- `design/scoring-system-architecture.md` - Scenario scoring architecture (historical TS paths)

### Plans and Tickets
- `plans/` - Proposals, performance audits, and early drafts for features (e.g., `plans/rl-training-performance-audit.md`)
- `tickets/` - Implementation tasks and open issues

Track current work on the [GitHub project board](https://github.com/users/eshaffer321/projects/1).
