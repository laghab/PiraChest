//! Fast multi-token + subsequence fuzzy scorer for the Ctrl+K Command Palette.

/// Scores how well `candidate` matches `query` (higher is better; `None` = no match).
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let c = candidate.to_ascii_lowercase();
    if c == q {
        return Some(1000);
    }
    if c.starts_with(&q) {
        return Some(750 - (c.len() as i32 - q.len() as i32).min(200));
    }
    if let Some(pos) = c.find(&q) {
        return Some(550 - pos as i32 * 2);
    }

    // Multi-token AND match
    let tokens: Vec<&str> = q.split_whitespace().collect();
    if tokens.len() > 1 && tokens.iter().all(|t| c.contains(t)) {
        return Some(400 - c.len() as i32 / 4);
    }

    // Ordered subsequence fallback
    let mut ci = c.chars();
    let mut score = 150i32;
    let mut consecutive = 0i32;
    for ch in q.chars().filter(|c| !c.is_whitespace()) {
        let mut found = false;
        let mut skipped = 0;
        for target in ci.by_ref() {
            if target == ch {
                found = true;
                break;
            }
            skipped += 1;
        }
        if !found {
            return None;
        }
        if skipped == 0 {
            consecutive += 1;
            score += 12 + consecutive * 4;
        } else {
            consecutive = 0;
            score -= skipped.min(8);
        }
    }
    Some(score.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_prefix_above_subsequence() {
        let exact = fuzzy_score("minerva", "Minerva").unwrap();
        let prefix = fuzzy_score("min", "Minerva").unwrap();
        let sub = fuzzy_score("mnv", "Minerva").unwrap();
        assert!(exact > prefix);
        assert!(prefix > sub);
        assert!(fuzzy_score("zzz", "Minerva").is_none());
    }
}
