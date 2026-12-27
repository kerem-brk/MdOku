# MdOku

[English](README.en.md)

Windows için sade ve hızlı Markdown okuyucu. Tek bir `.exe`, 1 MB'tan küçük. İçinde tarayıcı yok, boştayken işlemci kullanmaz, kendiliğinden internete bağlanmaz.

![MdOku, koyu tema ve içindekiler paneli](docs/koyu.png)

## Kullanım

`.md` dosyasını pencereye sürükle ya da pencereye tıklayıp seç. Diğer her şey sağ tık menüsünde.

| İşlem | Kısayol |
|---|---|
| Aç | `Ctrl+O` |
| Bul, sonraki, önceki | `Ctrl+F`, `F3`, `Shift+F3` |
| İçindekiler | `Ctrl+B` |
| Not Defteri'nde düzenle | `Ctrl+E` |
| Yazdır / PDF | `Ctrl+P` |
| Yakınlaştır | `Ctrl` + fare tekerleği, `Ctrl+0` |
| Bağlantıdan geri dön | `Alt+Sol` |

- Dosya başka bir programda değişince görüntü kendiliğinden yenilenir.
- Dosya, en son okuduğun yerden açılır.
- Tema, yazı tipi ve metin genişliği sağ tık menüsünde, **Görünüm** altında.

Komut satırından PDF: `MdOku.exe --pdf çıktı.pdf belge.md`

## Gizlilik

- İnternetteki resimler indirilmez, tıklanabilir bağlantı olarak gösterilir.
- Belgedeki bir bağlantı program çalıştıramaz. Markdown dışındaki yerel dosyalar yalnızca klasöründe gösterilir.
- Ayarlar ve son açılan dosyaların listesi yalnızca bu bilgisayarda, `%LOCALAPPDATA%\MdOku` klasöründe durur. Listeyi sağ tık menüsünden temizleyebilirsin.

## Sınırlar

SVG resimler, matematik formülleri ve Mermaid çizimleri gösterilmez. Uygulama imzasız olduğu için Windows ilk açılışta uyarı gösterebilir.

## Derleme

[Rust](https://rustup.rs) ve Visual Studio C++ araçları gerekir.

```powershell
cargo build --release
```

Klasör yolu çok uzunsa bağlayıcı `1104` hatası verebilir; projeyi daha kısa bir yola taşı.

## Lisans

[MIT](LICENSE)

Kullanılan kütüphanelerin lisansları: [THIRD-PARTY.md](THIRD-PARTY.md)
