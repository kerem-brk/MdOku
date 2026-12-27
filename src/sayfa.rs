//! Yazdırma için sayfalara bölme. Çizimden bağımsız, yalnızca ölçülerle çalışır.

#[derive(Default, Clone)]
pub struct Item {
    pub before: f32,
    pub after: f32,
    /// Üst ve alt boşluk dahil toplam yükseklik
    pub h: f32,
    /// Bölünebilecek yerler (satır sonları), bloğun üstünden ölçülür
    pub cuts: Vec<f32>,
    /// Yalnızca sayfaya hiç sığmıyorsa bölünür (tablo satırı)
    pub solid: bool,
    /// Bir sonraki blokla aynı sayfada kalır (başlık)
    pub keep_next: bool,
}

/// `y`: bloğun üst kenarının sayfadaki yeri; `from..to`: bu sayfada görünen dilim.
#[derive(Debug, PartialEq, Clone)]
pub struct Part {
    pub item: usize,
    pub y: f32,
    pub from: f32,
    pub to: f32,
}

pub fn paginate(items: &[Item], page: f32) -> Vec<Vec<Part>> {
    let mut pages: Vec<Vec<Part>> = vec![vec![]];
    let mut y = 0.0f32;
    for (i, it) in items.iter().enumerate() {
        if y > 0.0 && it.keep_next && y + chain(items, i, page) > page {
            pages.push(vec![]);
            y = 0.0;
        }
        let end = it.h - it.after;
        // Sayfa başındaki üst boşluk atlanır.
        let mut from = if y == 0.0 { it.before.min(end) } else { 0.0 };
        loop {
            let room = page - y;
            if end - from <= room + 0.01 {
                pages.last_mut().unwrap().push(Part { item: i, y: y - from, from, to: it.h });
                y += it.h - from;
                break;
            }
            let can_cut = !it.solid || end - it.before > page;
            let fits = |c: &&f32| **c > from && **c - from <= room;
            let cut = it.cuts.iter().filter(|_| can_cut).filter(fits).next_back().copied();
            // Sayfa sonunda tek satır bırakma.
            let lonely = y > 0.0 && cut.is_some() && it.cuts.iter().filter(|c| **c > from).position(|c| Some(*c) == cut) == Some(0);
            let cut = match cut {
                Some(c) if !lonely => c,
                _ if y > 0.0 => {
                    pages.push(vec![]);
                    y = 0.0;
                    from = from.max(it.before.min(end));
                    continue;
                }
                _ => from + page,
            };
            pages.last_mut().unwrap().push(Part { item: i, y: y - from, from, to: cut });
            pages.push(vec![]);
            y = 0.0;
            from = cut;
        }
    }
    if pages.len() > 1 && pages.last().is_some_and(|p| p.is_empty()) {
        pages.pop();
    }
    pages
}

/// Başlıklar ve ardından gelen ilk parçanın birlikte istediği yer.
fn chain(items: &[Item], i: usize, page: f32) -> f32 {
    let mut need = 0.0;
    for it in &items[i..] {
        if it.keep_next && need < page {
            need += it.h;
            continue;
        }
        let whole = it.h - it.after;
        return need + if it.solid { whole } else { it.cuts.get(1).copied().unwrap_or(whole).min(whole) };
    }
    need
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text(lines: usize) -> Item {
        Item { h: lines as f32 * 10.0 + 5.0, after: 5.0, cuts: (1..lines).map(|n| n as f32 * 10.0).collect(), ..Default::default() }
    }

    #[test]
    fn hicbir_satir_kaybolmaz() {
        let items: Vec<Item> = (0..200).map(|i| Item { solid: i % 7 == 0, keep_next: i % 5 == 0, before: (i % 3) as f32, ..text(1 + i * 7 % 40) }).collect();
        for page in [35.0, 100.0, 333.0] {
            let pages = paginate(&items, page);
            let mut at = vec![0.0f32; items.len()];
            for p in &pages {
                assert!(!p.is_empty());
                for s in p {
                    let it = &items[s.item];
                    assert!(s.from <= at[s.item] + it.before + 0.01 && s.to > s.from);
                    assert!(s.y + s.from >= -0.01 && s.y + s.to.min(it.h - it.after) <= page + 0.02);
                    at[s.item] = s.to;
                }
            }
            assert!(items.iter().zip(&at).all(|(i, a)| *a == i.h));
        }
    }

    #[test]
    fn baslik_yalniz_kalmaz() {
        let head = Item { h: 10.0, keep_next: true, ..Default::default() };
        let p = paginate(&[text(8), head, text(5)], 100.0);
        assert_eq!(p.iter().map(|p| p.iter().map(|s| s.item).collect::<Vec<_>>()).collect::<Vec<_>>(), [vec![0], vec![1, 2]]);
    }

    #[test]
    fn tablo_satiri_bolunmez() {
        let row = Item { solid: true, ..text(5) };
        let p = paginate(&[text(7), row], 100.0);
        assert_eq!((p.len(), p[1][0].from), (2, 0.0));
        assert_eq!(paginate(&[], 100.0).len(), 1);
        assert_eq!(paginate(&[Item { h: 250.0, ..Default::default() }], 100.0).len(), 3);
    }
}
