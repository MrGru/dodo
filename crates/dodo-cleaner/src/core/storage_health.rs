//! The Storage Health hero's figures: how much a scan found, split into the
//! three tiers the hero draws — Safe, Dev cache and Review.
//!
//! **The tiers are mutually exclusive and sum to the total**, so the hero's
//! chips always add up to its headline. An item's [`RiskLevel`] decides first
//! — anything not [`RiskLevel::SafeRecreatable`] is Review, whichever category
//! found it, because "review before removing" is a property of the item, not
//! of where it lives. A safe item is then Dev cache when its category is a
//! developer tool's cache, and Safe otherwise.
//!
//! **Sizes are summed from the items, never read from
//! `CategoryScanResult::estimated_reclaimable_bytes`**: that figure is the
//! scanner's at scan time and nothing updates it after a cleanup or a Keep,
//! whereas the items are what those remove. It is also the measure the
//! selection already uses (`CategoryState::selected_reclaimable_bytes`), so
//! the sidebar badge, the hero and the Review & Clean bar agree.
//!
//! A breakdown is computed where a category's items change and held on its
//! `CategoryState`, so a frame reads a few integers rather than walking every
//! item of every category — see the root `AGENTS.md` on cheap `render` bodies.

use crate::core::category::CleanerCategory;
use crate::core::item::CleanableItem;
use crate::core::risk::RiskLevel;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HealthTier {
    Safe,
    DevCache,
    Review,
}

impl HealthTier {
    pub fn of(item: &CleanableItem) -> Self {
        if item.risk != RiskLevel::SafeRecreatable {
            HealthTier::Review
        } else if is_developer_cache(item.category) {
            HealthTier::DevCache
        } else {
            HealthTier::Safe
        }
    }
}

/// The categories whose contents are a developer tool's own cache.
fn is_developer_cache(category: CleanerCategory) -> bool {
    matches!(
        category,
        CleanerCategory::XcodeJunk
            | CleanerCategory::HomebrewCache
            | CleanerCategory::NodeToolingCache
            | CleanerCategory::DockerCache
            | CleanerCategory::AiApps
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct StorageBreakdown {
    pub safe: u64,
    pub dev_cache: u64,
    pub review: u64,
}

impl StorageBreakdown {
    pub fn of(items: &[CleanableItem]) -> Self {
        items.iter().fold(Self::default(), |mut sum, item| {
            let tier = match HealthTier::of(item) {
                HealthTier::Safe => &mut sum.safe,
                HealthTier::DevCache => &mut sum.dev_cache,
                HealthTier::Review => &mut sum.review,
            };
            *tier = tier.saturating_add(item.logical_size);
            sum
        })
    }

    pub fn total(self) -> u64 {
        self.safe
            .saturating_add(self.dev_cache)
            .saturating_add(self.review)
    }

    pub fn plus(self, other: Self) -> Self {
        Self {
            safe: self.safe.saturating_add(other.safe),
            dev_cache: self.dev_cache.saturating_add(other.dev_cache),
            review: self.review.saturating_add(other.review),
        }
    }

    /// The share of the total that needs no review (Safe plus Dev cache), as
    /// a whole percentage — what the hero's ring draws. `0` for an empty
    /// breakdown rather than a division by zero.
    pub fn safe_share_percent(self) -> u8 {
        let total = self.total();
        if total == 0 {
            return 0;
        }
        let safe = self.safe.saturating_add(self.dev_cache) as f64;
        (safe / total as f64 * 100.).round() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::item::{CleanableItemId, ItemMetadata};
    use crate::core::risk::SelectionPolicy;

    fn item(category: CleanerCategory, risk: RiskLevel, size: u64) -> CleanableItem {
        CleanableItem {
            id: CleanableItemId(size),
            category,
            group: None,
            display_name: String::new(),
            path: "/tmp/x".into(),
            logical_size: size,
            allocated_size: None,
            modified_at: None,
            last_accessed_at: None,
            risk,
            selection_policy: SelectionPolicy::SelectedByDefault,
            capabilities: Vec::new(),
            explanation: String::new(),
            warnings: Vec::new(),
            metadata: ItemMetadata::Generic,
        }
    }

    #[test]
    fn risk_decides_before_category_and_the_tiers_sum_to_the_total() {
        let items = [
            item(CleanerCategory::UserCache, RiskLevel::SafeRecreatable, 100),
            item(CleanerCategory::XcodeJunk, RiskLevel::SafeRecreatable, 20),
            // A developer category's risky item is Review, not Dev cache.
            item(CleanerCategory::AiApps, RiskLevel::UserData, 3),
            item(
                CleanerCategory::LargeOldFiles,
                RiskLevel::ReviewRecommended,
                4,
            ),
        ];
        let breakdown = StorageBreakdown::of(&items);
        assert_eq!(
            breakdown,
            StorageBreakdown {
                safe: 100,
                dev_cache: 20,
                review: 7
            }
        );
        assert_eq!(breakdown.total(), 127);
        assert_eq!(breakdown.plus(breakdown).total(), 254);
    }

    #[test]
    fn safe_share_counts_dev_cache_and_survives_an_empty_breakdown() {
        assert_eq!(StorageBreakdown::default().safe_share_percent(), 0);
        let breakdown = StorageBreakdown {
            safe: 50,
            dev_cache: 24,
            review: 26,
        };
        assert_eq!(breakdown.safe_share_percent(), 74);
    }
}
