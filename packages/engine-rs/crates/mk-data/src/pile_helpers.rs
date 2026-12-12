//! Generic shuffled draw/discard pile helpers shared across token pile modules.

use mk_types::rng::RngState;

/// Expand `(item, copies)` pairs via `make_token`, shuffle with `rng`, and return the draw pile.
pub(crate) fn create_shuffled_pile<T, I: Copy>(
    items: impl IntoIterator<Item = (I, u32)>,
    mut make_token: impl FnMut(I) -> T,
    rng: &mut RngState,
) -> Vec<T> {
    let mut tokens = Vec::new();
    for (item, copies) in items {
        for _ in 0..copies {
            tokens.push(make_token(item));
        }
    }
    rng.shuffle(&mut tokens);
    tokens
}

/// Draw the top token (index 0) from `draw`.
///
/// If `draw` is empty and `discard` is non-empty, reshuffles `discard` into `draw`
/// before drawing. Returns `None` when both piles are empty.
pub(crate) fn draw_from_piles<T>(
    draw: &mut Vec<T>,
    discard: &mut Vec<T>,
    rng: &mut RngState,
) -> Option<T> {
    if !draw.is_empty() {
        return Some(draw.remove(0));
    }
    if discard.is_empty() {
        return None;
    }

    let mut reshuffled = std::mem::take(discard);
    rng.shuffle(&mut reshuffled);
    *draw = reshuffled;

    if draw.is_empty() {
        None
    } else {
        Some(draw.remove(0))
    }
}

/// Push a discarded token onto `discard`.
pub(crate) fn discard_to_pile<T: Clone>(discard: &mut Vec<T>, token: &T) {
    discard.push(token.clone());
}
