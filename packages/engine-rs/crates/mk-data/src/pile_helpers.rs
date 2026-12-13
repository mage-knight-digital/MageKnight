//! Generic shuffled draw/discard pile helpers shared across token pile modules.

use mk_types::rng::RngState;

/// Key-indexed pair of `(draw, discard)` token vectors with shared draw-with-reshuffle and discard operations.
pub trait TokenPileStore<K, T> {
    /// When `true`, tokens are drawn from the back (`pop()`) rather than index `0` (`remove(0)`).
    const DRAW_FROM_BACK: bool = false;

    fn piles_mut(&mut self, key: K) -> (&mut Vec<T>, &mut Vec<T>);

    /// Draw the next token from `key`'s draw pile.
    ///
    /// If `draw` is empty and `discard` is non-empty, reshuffles `discard` into `draw`
    /// before drawing. Returns `None` when both piles are empty.
    fn draw_token(&mut self, key: K, rng: &mut RngState) -> Option<T> {
        let (draw, discard) = self.piles_mut(key);
        if draw.is_empty() {
            if discard.is_empty() {
                return None;
            }
            let mut reshuffled = std::mem::take(discard);
            rng.shuffle(&mut reshuffled);
            *draw = reshuffled;
        }

        if Self::DRAW_FROM_BACK {
            draw.pop()
        } else {
            Some(draw.remove(0))
        }
    }

    /// Push a discarded token onto `key`'s discard pile.
    fn discard_token(&mut self, key: K, token: &T)
    where
        T: Clone,
    {
        let (_, discard) = self.piles_mut(key);
        discard.push(token.clone());
    }
}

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
