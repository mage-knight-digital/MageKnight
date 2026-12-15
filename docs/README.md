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
- `design/adding-new-card-effects.md` - How to model card effect systems
- `design/enemy-targeting-effects.md` - Enemy targeting rules
- `design/mana-draw-powered-effect.md` - Multi-step powered effects
- `design/tactic-effects-design.md` - Tactic effects
- `design/incremental-combat-allocation.md` - Combat allocation design
- `design/concentration-card-boost.md` - Concentration boost effect

### Plans and Tickets
- `plans/` - Proposals and early drafts for features
- `tickets/` - Implementation tasks and open issues

Track current work on the [GitHub project board](https://github.com/users/eshaffer321/projects/1).
