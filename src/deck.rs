//! The shuffle bag that makes sure a photo is never dealt twice in a round.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rand::seq::SliceRandom;
use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};

/// A shuffled queue of media items.
///
/// Items are popped off the end of the queue. Once the queue is empty a round
/// is complete and the caller can build a fresh one.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Round {
    pub number: usize,
    /// Number of items that can still be dealt in this round.
    pub total: usize,
    /// Number of items that have actually been shown so far.
    pub dealt: usize,
    #[serde(default)]
    pub photos_dealt: usize,
    #[serde(default)]
    pub videos_dealt: usize,
    #[serde(default)]
    pub skipped_in_session: usize,
    #[serde(default)]
    pub elapsed_secs: f64,
    remaining: Vec<PathBuf>,
}

impl Round {
    /// Build a new shuffled round.
    ///
    /// If `avoid_immediate` is the first card in the new shuffle, it is swapped
    /// with another card so that a new round doesn't open with the exact same
    /// photo that just closed the previous one.
    pub fn new(
        photos: &[PathBuf],
        number: usize,
        avoid_immediate: Option<&Path>,
        rng: &mut impl Rng,
    ) -> Self {
        let mut remaining = photos.to_vec();
        remaining.shuffle(rng);

        if remaining.len() > 1
            && let Some(avoid) = avoid_immediate
            && remaining.last().map(PathBuf::as_path) == Some(avoid)
        {
            let last = remaining.len() - 1;
            let swap_with = rng.random_range(0..last);
            remaining.swap(last, swap_with);
        }

        Self {
            number,
            total: remaining.len(),
            dealt: 0,
            photos_dealt: 0,
            videos_dealt: 0,
            skipped_in_session: 0,
            elapsed_secs: 0.0,
            remaining,
        }
    }

    /// Deal the next item.
    pub fn next(&mut self) -> Option<PathBuf> {
        self.remaining.pop()
    }

    /// Put an in-flight dealt item back into the queue (used when persisting a
    /// session mid-load so exiting doesn't lose the card).
    pub fn restore_pending(&mut self, path: PathBuf) {
        if !self.remaining.contains(&path) {
            self.remaining.push(path);
        }
    }

    /// Peek at the next item to be dealt without removing it (used for background preload).
    pub fn peek_next(&self) -> Option<&Path> {
        self.remaining.last().map(PathBuf::as_path)
    }

    /// Record that the last dealt item was shown successfully.
    pub fn mark_dealt(&mut self, is_video: bool) {
        self.dealt = self.dealt.saturating_add(1);
        if is_video {
            self.videos_dealt = self.videos_dealt.saturating_add(1);
        } else {
            self.photos_dealt = self.photos_dealt.saturating_add(1);
        }
    }

    /// An item was in this round but can't be read. Remove it from the
    /// denominator so the "x / y" counter stays honest.
    pub fn mark_unreadable(&mut self) {
        self.total = self.total.saturating_sub(1);
    }

    /// Remove a path that is still waiting in the queue and adjust `total`.
    pub fn remove_pending(&mut self, path: &Path) {
        let before = self.remaining.len();
        self.remaining.retain(|item| item != path);
        let removed = before - self.remaining.len();
        if removed > 0 {
            self.total = self.total.saturating_sub(removed);
        }
    }

    /// Mark the currently shown item as excluded for this session.
    pub fn mark_excluded_current(&mut self) {
        self.skipped_in_session = self.skipped_in_session.saturating_add(1);
    }

    /// Validate that a restored round only references files in `library` and
    /// still makes sense to resume.
    pub fn sanitized_for_library(&self, library: &[PathBuf]) -> Option<Self> {
        let allowed: HashSet<&PathBuf> = library.iter().collect();
        let remaining: Vec<PathBuf> = self
            .remaining
            .iter()
            .filter(|path| allowed.contains(*path))
            .cloned()
            .collect();

        if remaining.is_empty() || remaining.len() >= library.len() {
            return None;
        }

        let mut cloned = self.clone();
        cloned.remaining = remaining;
        cloned.total = cloned.dealt.saturating_add(cloned.remaining.len());
        Some(cloned)
    }

    pub fn is_complete(&self) -> bool {
        self.remaining.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::Round;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use std::path::PathBuf;

    fn photos(n: usize) -> Vec<PathBuf> {
        (0..n)
            .map(|i| PathBuf::from(format!("/photos/{i:02}.jpg")))
            .collect()
    }

    #[test]
    fn every_photo_is_dealt_exactly_once() {
        let photos = photos(20);
        let mut rng = StdRng::seed_from_u64(7);
        let mut round = Round::new(&photos, 1, None, &mut rng);

        let mut seen = Vec::new();
        while let Some(photo) = round.next() {
            assert!(!seen.contains(&photo), "dealt a duplicate: {photo:?}");
            seen.push(photo);
            round.mark_dealt(false);
        }

        assert_eq!(round.dealt, 20);
        assert_eq!(round.photos_dealt, 20);
        assert_eq!(round.videos_dealt, 0);
        assert_eq!(round.total, 20);
        assert!(round.is_complete());
        assert_eq!(seen.len(), photos.len());
        for photo in photos {
            assert!(seen.contains(&photo));
        }
    }

    #[test]
    fn new_round_does_not_start_with_the_previous_photo() {
        let photos = photos(8);
        let avoid = photos[3].clone();

        for seed in 0..100 {
            let mut rng = StdRng::seed_from_u64(seed);
            let mut round = Round::new(&photos, 2, Some(avoid.as_path()), &mut rng);
            assert_ne!(round.next().as_deref(), Some(avoid.as_path()));
        }
    }

    #[test]
    fn a_single_photo_round_is_a_special_case() {
        let photos = photos(1);
        let mut rng = StdRng::seed_from_u64(1);
        let mut round = Round::new(&photos, 1, Some(photos[0].as_path()), &mut rng);
        assert_eq!(round.next(), Some(photos[0].clone()));
        assert!(round.is_complete());
    }

    #[test]
    fn unreadable_photos_leave_the_denominator() {
        let photos = photos(4);
        let mut rng = StdRng::seed_from_u64(3);
        let mut round = Round::new(&photos, 1, None, &mut rng);
        round.mark_unreadable();
        assert_eq!(round.total, 3);
        assert_eq!(round.dealt, 0);
    }

    #[test]
    fn restore_pending_puts_in_flight_card_back_without_changing_total() {
        let photos = photos(3);
        let mut rng = StdRng::seed_from_u64(11);
        let mut round = Round::new(&photos, 1, None, &mut rng);
        let original_total = round.total;
        let first = round.next().expect("first card");
        assert_eq!(round.remaining.len(), 2);
        round.restore_pending(first.clone());
        assert!(!round.is_complete());
        assert_eq!(round.remaining.len(), 3);
        assert_eq!(round.total, original_total);
        assert!(round.peek_next().is_some());
    }

    #[test]
    fn sanitized_round_drops_missing_files_and_fixes_total() {
        let all = photos(4);
        let mut rng = StdRng::seed_from_u64(5);
        let mut round = Round::new(&all, 2, None, &mut rng);
        let first = round.next().expect("first");
        round.mark_dealt(false);

        // Keep the already-dealt item and 2 of the 3 remaining items.
        let mut kept: Vec<PathBuf> = all
            .iter()
            .filter(|path| **path != first)
            .take(2)
            .cloned()
            .collect();
        kept.push(first.clone());

        let restored = round
            .sanitized_for_library(&kept)
            .expect("should restore partial round");
        assert!(restored.remaining.iter().all(|path| kept.contains(path)));
        assert_eq!(restored.remaining.len(), 2);
        assert_eq!(restored.total, restored.dealt + restored.remaining.len());

        // If every file on disk is still undealt, start fresh instead of keeping stale dealt count.
        let only_undealt: Vec<PathBuf> = kept.into_iter().filter(|p| *p != first).collect();
        assert!(round.sanitized_for_library(&only_undealt).is_none());
    }
}
