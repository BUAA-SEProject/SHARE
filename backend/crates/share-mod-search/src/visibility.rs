//! DI21 逐页可见性核对：按权威发布状态移除不可公开对象，不补位。

use share_domain::{AchievementStatus, ScholarStatus};

/// 一页过滤结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibilityPage<T> {
    pub items: Vec<T>,
    pub visibility_adjusted: bool,
    pub removed_in_page: usize,
}

/// 成果是否对公众可出现在检索页 / 代表成果列表中。
pub fn achievement_publicly_listed(status: &AchievementStatus) -> bool {
    matches!(status, AchievementStatus::Published)
}

/// 学者是否对公众可出现在检索结果中。
pub fn scholar_publicly_listed(status: &ScholarStatus) -> bool {
    matches!(status, ScholarStatus::Published)
}

/// 过滤一页成果：移除 hidden / merged / split / pending / rejected 等，保持相对顺序，不补位。
pub fn filter_achievement_page<T, F>(
    page: Vec<T>,
    status_of: F,
) -> VisibilityPage<T>
where
    F: Fn(&T) -> AchievementStatus,
{
    let original_len = page.len();
    let items: Vec<T> = page
        .into_iter()
        .filter(|item| achievement_publicly_listed(&status_of(item)))
        .collect();
    let removed_in_page = original_len.saturating_sub(items.len());
    VisibilityPage {
        visibility_adjusted: removed_in_page > 0,
        removed_in_page,
        items,
    }
}

/// 过滤一页学者：仅保留 `published`。
pub fn filter_scholar_page<T, F>(page: Vec<T>, status_of: F) -> VisibilityPage<T>
where
    F: Fn(&T) -> ScholarStatus,
{
    let original_len = page.len();
    let items: Vec<T> = page
        .into_iter()
        .filter(|item| scholar_publicly_listed(&status_of(item)))
        .collect();
    let removed_in_page = original_len.saturating_sub(items.len());
    VisibilityPage {
        visibility_adjusted: removed_in_page > 0,
        removed_in_page,
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use share_domain::AchievementId;
    use uuid::Uuid;

    #[derive(Debug, PartialEq)]
    struct Row {
        id: u8,
        status: AchievementStatus,
    }

    #[test]
    fn removes_hidden_without_backfill() {
        let page = vec![
            Row {
                id: 1,
                status: AchievementStatus::Published,
            },
            Row {
                id: 2,
                status: AchievementStatus::Hidden,
            },
            Row {
                id: 3,
                status: AchievementStatus::Published,
            },
        ];
        let out = filter_achievement_page(page, |r| r.status.clone());
        assert_eq!(out.removed_in_page, 1);
        assert!(out.visibility_adjusted);
        assert_eq!(out.items.iter().map(|r| r.id).collect::<Vec<_>>(), vec![1, 3]);
    }

    #[test]
    fn removes_merged_and_split() {
        let page = vec![
            Row {
                id: 1,
                status: AchievementStatus::Merged {
                    replacement_id: AchievementId(Uuid::nil()),
                },
            },
            Row {
                id: 2,
                status: AchievementStatus::Split {
                    replacement_ids: vec![AchievementId(Uuid::nil())],
                },
            },
            Row {
                id: 3,
                status: AchievementStatus::PendingReview,
            },
        ];
        let out = filter_achievement_page(page, |r| r.status.clone());
        assert!(out.items.is_empty());
        assert_eq!(out.removed_in_page, 3);
        assert!(out.visibility_adjusted);
    }

    #[test]
    fn untouched_page_not_adjusted() {
        let page = vec![Row {
            id: 1,
            status: AchievementStatus::Published,
        }];
        let out = filter_achievement_page(page, |r| r.status.clone());
        assert!(!out.visibility_adjusted);
        assert_eq!(out.removed_in_page, 0);
        assert_eq!(out.items.len(), 1);
    }

    #[test]
    fn scholar_hidden_removed() {
        #[derive(Debug)]
        struct S {
            status: ScholarStatus,
        }
        let page = vec![
            S {
                status: ScholarStatus::Published,
            },
            S {
                status: ScholarStatus::Hidden,
            },
        ];
        let out = filter_scholar_page(page, |s| s.status.clone());
        assert_eq!(out.removed_in_page, 1);
        assert_eq!(out.items.len(), 1);
    }
}
