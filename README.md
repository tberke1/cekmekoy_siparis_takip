# Sipariş Takip (Rust + Vercel + Neon Postgres)

Hızlı sipariş kaydı, günlük stok kontrollü menü yönetimi, veresiye/ödenmemiş borç takibi ve grafikli Excel (`.xlsx`) raporlama uygulaması.

## Özellikler
- **Sipariş Kaydı**: Öğrenci numarası (1–107) veya `0` / `Hoca` modu (hocalar için ad + soyad zorunlu), önceki siparişlerden otomatik ad tamamlama, atomik stok kontrolü.
- **Ultra-Hızlı Menü Ekleme**:
  - Tek satırda `Ürün | Fiyat | Stok` + `Enter` ile seri giriş
  - Son eklenen ürünlerden **tek tıkla menüye ekleme** çipleri
  - **Toplu yapıştırma** (`Pilav 80 40`, `Ayran 20 60` şeklinde çok satırlı ekleme)
  - Tek tıkla **önceki menü gününü kopyalama** ve mevcut ürüne **+5 stok** ekleme
- **Ödenmemişler**: Kişi bazlı gruplanmış borç listesi, tekil ve toplu (`Hepsini Ödendi Yap`) tahsilat.
- **Rapor & Excel Yedek**: Tarih aralığına göre özet KPI'lar ve ürün bazlı tablo; indirilebilir çok sayfalı `.xlsx` raporu (`Özet`, `Ürün Bazlı` sütun grafikli, `Günlük`, `Kişi Bazlı`, `Detay`) ve tam Excel yedeği.

## Kurulum & Çalıştırma
```bash
# Yerel sunucu (veritabanı yoksa local_data.json kullanır)
cargo run --bin local

# Testler
cargo test
```

## Vercel + Neon Postgres Bağlantısı
Uygulama `DATABASE_URL` veya `POSTGRES_URL` ortam değişkenini gördüğünde otomatik olarak PostgreSQL kullanır ve gerekli tabloları (`menu_items`, `orders`) ilk istekte oluşturur.

1. Vercel Dashboard'da projenizi açın -> **Storage** -> **Create Database** -> **Neon (Serverless Postgres)**.
2. Oluşturulan veritabanını projeye bağlayın (`DATABASE_URL` otomatik eklenir).
3. Yeniden deploy edin (`vercel --prod`).
