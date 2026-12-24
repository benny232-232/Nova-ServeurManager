//! Utilitaires de différence de texte pour l'historique NOVA AI Studio.
//!
//! Équivalent de `difflib.unified_diff` (en-têtes `---`/`+++`, hunks `@@ -a,b +c,d @@`,
//! lignes de contexte préfixées par une espace, suppressions `-`, ajouts `+`).

const MAX_DIFF_CHARS: usize = 120_000;

/// Opcode de différence : (tag, i1, i2, j1, j2) avec tag ∈ {'e','r','d','i'}.
type Opcode = (char, usize, usize, usize, usize);

fn gap_op(i1: usize, i2: usize, j1: usize, j2: usize) -> Opcode {
    if i1 == i2 {
        ('i', i1, i2, j1, j2)
    } else if j1 == j2 {
        ('d', i1, i2, j1, j2)
    } else {
        ('r', i1, i2, j1, j2)
    }
}

/// Calcule une suite d'opcodes (égal / remplacement / suppression / insertion) entre deux listes de lignes.
fn build_opcodes(a: &[&str], b: &[&str]) -> Vec<Opcode> {
    let mut ops: Vec<Opcode> = Vec::new();
    let mut pre = 0usize;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let max_suf = (a.len() - pre).min(b.len() - pre);
    let mut suf = 0usize;
    while suf < max_suf && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }
    if pre > 0 {
        ops.push(('e', 0, pre, 0, pre));
    }
    let a_mid = &a[pre..a.len() - suf];
    let b_mid = &b[pre..b.len() - suf];
    let m = a_mid.len();
    let n = b_mid.len();

    // Plus longue sous-séquence commune sur la partie centrale (bornée pour la mémoire).
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    if m > 0 && n > 0 && m.saturating_mul(n) <= 16_000_000 {
        let width = n + 1;
        let mut dp = vec![0u32; (m + 1) * width];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * width + j] = if a_mid[i] == b_mid[j] {
                    1 + dp[(i + 1) * width + j + 1]
                } else {
                    dp[(i + 1) * width + j].max(dp[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < m && j < n {
            if a_mid[i] == b_mid[j] {
                pairs.push((pre + i, pre + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * width + j] >= dp[i * width + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }

    let mut pos_a = pre;
    let mut pos_b = pre;
    for (ia, ib) in pairs {
        if ia > pos_a || ib > pos_b {
            ops.push(gap_op(pos_a, ia, pos_b, ib));
        }
        let (s1, e1, s2, e2) = (ia, ia + 1, ib, ib + 1);
        if let Some(last) = ops.last_mut() {
            if last.0 == 'e' && last.2 == s1 && last.4 == s2 {
                last.2 = e1;
                last.4 = e2;
            } else {
                ops.push(('e', s1, e1, s2, e2));
            }
        } else {
            ops.push(('e', s1, e1, s2, e2));
        }
        pos_a = ia + 1;
        pos_b = ib + 1;
    }
    let end_a = a.len() - suf;
    let end_b = b.len() - suf;
    if end_a > pos_a || end_b > pos_b {
        ops.push(gap_op(pos_a, end_a, pos_b, end_b));
    }
    if suf > 0 {
        let (s1, e1, s2, e2) = (end_a, a.len(), end_b, b.len());
        if let Some(last) = ops.last_mut() {
            if last.0 == 'e' && last.2 == s1 && last.4 == s2 {
                last.2 = e1;
                last.4 = e2;
            } else {
                ops.push(('e', s1, e1, s2, e2));
            }
        } else {
            ops.push(('e', s1, e1, s2, e2));
        }
    }
    ops
}

/// Regroupe les opcodes en hunks avec `n` lignes de contexte (comme `SequenceMatcher.get_grouped_opcodes`).
fn grouped_opcodes(ops: &[Opcode], n: usize) -> Vec<Vec<Opcode>> {
    if ops.is_empty() {
        return Vec::new();
    }
    let mut codes: Vec<Opcode> = ops.to_vec();
    if codes[0].0 == 'e' {
        let (tag, i1, i2, j1, j2) = codes[0];
        codes[0] = (tag, i1.max(i2.saturating_sub(n)), i2, j1.max(j2.saturating_sub(n)), j2);
    }
    if let Some(last) = codes.last_mut() {
        if last.0 == 'e' {
            let (tag, i1, i2, j1, j2) = *last;
            *last = (tag, i1, i2.min(i1.saturating_add(n)), j1, j2.min(j1.saturating_add(n)));
        }
    }
    let nn = n.saturating_mul(2);
    let mut groups: Vec<Vec<Opcode>> = Vec::new();
    let mut group: Vec<Opcode> = Vec::new();
    for &(tag, mut i1, i2, mut j1, j2) in &codes {
        if tag == 'e' && i2 - i1 > nn {
            group.push((tag, i1, i2.min(i1.saturating_add(n)), j1, j2.min(j1.saturating_add(n))));
            groups.push(std::mem::take(&mut group));
            i1 = i1.max(i2.saturating_sub(n));
            j1 = j1.max(j2.saturating_sub(n));
        }
        group.push((tag, i1, i2, j1, j2));
    }
    if !group.is_empty() && !(group.len() == 1 && group[0].0 == 'e') {
        groups.push(group);
    }
    groups
}

/// Formatage d'une plage pour l'en-tête de hunk (`_format_range_unified` de difflib).
fn format_range(start: usize, stop: usize) -> String {
    let beginning = start + 1;
    let length = stop.saturating_sub(start);
    if length == 1 {
        format!("{beginning}")
    } else if length == 0 {
        format!("{},0", beginning - 1)
    } else {
        format!("{beginning},{length}")
    }
}

/// Différence unifiée entre deux textes (identique à `unified_diff` Python, tronquée à 120 000 caractères).
pub fn unified_diff(old: &str, new: &str, fromfile: &str, tofile: &str, context: usize) -> String {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let ops = build_opcodes(&a, &b);
    if !ops.iter().any(|op| op.0 != 'e') {
        return String::new();
    }
    let mut out: Vec<String> = Vec::new();
    out.push(format!("--- {fromfile}"));
    out.push(format!("+++ {tofile}"));
    for group in grouped_opcodes(&ops, context) {
        let first = group[0];
        let last = *group.last().unwrap_or(&first);
        out.push(format!(
            "@@ -{} +{} @@",
            format_range(first.1, last.2),
            format_range(first.3, last.4)
        ));
        for &(tag, i1, i2, j1, j2) in &group {
            if tag == 'e' {
                for line in &a[i1..i2] {
                    out.push(format!(" {line}"));
                }
                continue;
            }
            if tag == 'r' || tag == 'd' {
                for line in &a[i1..i2] {
                    out.push(format!("-{line}"));
                }
            }
            if tag == 'r' || tag == 'i' {
                for line in &b[j1..j2] {
                    out.push(format!("+{line}"));
                }
            }
        }
    }
    let mut text = out.join("\n");
    if text.chars().count() > MAX_DIFF_CHARS {
        let truncated: String = text.chars().take(MAX_DIFF_CHARS).collect();
        text = format!("{truncated}\n… (différence tronquée)");
    }
    text
}
