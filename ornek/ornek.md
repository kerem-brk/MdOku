---
baslik: gizli kalmalı
---
# MdOku örnek belge

Bu paragrafta **kalın**, *italik*, ~~üstü çizili~~, `satır içi kod` ve [bir bağlantı](https://example.com) var. Türkçe harfler: ığüşöç İĞÜŞÖÇ. Emoji: 🚀 ✅

## Listeler

- Birinci madde
- İkinci madde, oldukça uzun bir metin içeriyor ki satır sonuna gelince düzgün biçimde aşağı kaydığını ve hizanın bozulmadığını görebilelim
  - İç içe madde
    1. Numaralı
    2. İkinci
- [x] Yapıldı
- [ ] Yapılacak

## Tablo

| Özellik | Açıklama | Değer |
|:--|:--|--:|
| Hız | Yalnızca ekranda görünen kısım işlenir, gerisi kaydırınca hazırlanır | 12 |
| `kod` | **Kalın** hücre | 3.400 |
| Kısa | Bir | 1 |

> Alıntı metni burada.
>
> İkinci paragraf.

> [!WARNING]
> Bu bir uyarı kutusu.

### Kod

```rust
fn main() {
	let ad = "dünya";
    println!("Merhaba {ad}!"); // sekme ve boşluk
}
```

```python
# Fibonacci
def fib(n: int) -> list:
    """Çok satırlı
    açıklama"""
    a, b = 0, 1
    return [a for _ in range(n)]
```

```json
{ "ad": "MdOku", "sürüm": 1.1, "hızlı": true }
```

![Simge](simge.png)

![Uzak resim](https://example.com/a.png)

---

<p align="center">HTML <b>paragraf</b></p>

[Başa dön](#mdoku-örnek-belge)
