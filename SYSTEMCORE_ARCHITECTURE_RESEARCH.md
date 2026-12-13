# SystemCore mimari araştırması

**13 Aralık 2026 · Windows x64 · Son mimari inceleme için karar belgesi**

## 1. Yönetici özeti

**Karar önerisi.** Mevcut Rust katmanlarını koruyun. Tauri ve CLI arasına tek bir süreç içi uygulama kütüphanesi ekleyin. İlk dikey dilim, kullanıcının seçtiği Bluetooth klavyeyi güvenle tanısın, erişilebilen standart bilgileri göstersin, destek gerekçelerini açıklasın ve seçimi hatırlasın. Üreticiye özel denetimler yalnız aynı bağlantı modu ve doğrulanmış donanım kapsamı için açılsın.

**Kesin sınır.** Dağıtılan EXE, çevrimdışı olarak bilinen imzaları eşleştirebilir ve standart hizmetleri yorumlayabilir. Herhangi bir bilinmeyen klavyenin özel protokolünü güvenilir biçimde otomatik çözemez. Aynı tanımlayıcı ve rapor uzunluğu farklı komut anlamlarıyla uyumludur. Gözlemlenebilir veride komutun etkisi, kalıcılığı veya güvenli geri dönüşü bulunmayabilir. Klavyenin Windows’ta yazı yazabilmesi, uygulamaya RGB ya da makro kanalı açıldığını göstermez.

**Öncelikli üç bulgu**

1. Yerel masaüstü ve AULA çalışması henüz izlenmiyor. Kök çalışma alanının yeni üyeliği de yerel. Bugünkü Git ucundan aynı ürünü elde etmek mümkün görünmüyor. Önce yerel emeği koruyup yayın sınırını düzeltin.
2. Kablolu F87 Pro için ciddi bir doğrulama ve denetim altyapısı var. Bluetooth tarafı bugün Windows PnP bilgisiyle sınırlı. Kablolu protokolü kablosuza taşımak için kanıt yok.
3. Geçmişte aygıt seri bilgileri, yerel araştırmada örneğe özgü kimlikler ve mevcut dağıtım ikilisinde kullanıcı profili yolu bulunuyor. Genel tanı çıktısı da paylaşılmadan önce ayrıştırılmalı.

**İlk sürüm varsayımı.** Güncel, desteklenen Windows 11 x64, standart kullanıcı, yerel çalışma, tek etkin hedef. Birden fazla cihaz listelenebilir. İlk sürümde bulut, sürücü, ayrı servis, çevrimiçi model, ücretli API veya kullanıcı eklenti kodu gerekmiyor. Üreticiye özel Bluetooth yazması sürüm önkoşulu yapılırsa doğrulanmış bir cihaz şarttır.

## 2. Mevcut depo ve kanıtlar

**Yöntem.** Yerel `main` ve yereldeki `origin/main` referansı `93c2c20`. Sığ olmayan depoda erişilebilir iki commit ile disk üzerindeki çalışma ağacı incelendi. İzlenen 12 dosyada önceden var olan değişiklikler, ayrıca izlenmeyen uygulama, AULA paketi, profil, Windows telemetri kaynağı ve araştırma var. Aşağıdaki satırlar disk sürümüne aittir. **Kod** statik incelemeyi, **kayıt** depodaki önceki deney beyanını, **dış kaynak** bağlantılı belgeleri, **öneri** gelecekteki tasarımı, **donanım** fiziksel doğrulama gereğini belirtir. Kurulum, derleme, test, uygulama çalıştırma, aygıt sorgusu veya Git değişikliği yapılmadı. Mevcut ikililer yalnız veri sızıntısı açısından okundu.

Kısa yol gösteriminde `C/` = `crates/`, `A/` = `crates/system-device-aula/src/`, `D/` = `apps/aula-desktop/`, `W/` = `crates/system-platform-windows/src/`. Diğer yollar depo köküne göredir.

| Kod kanıtı | Bugünkü davranış ve sonuç |
|---|---|
| `Cargo.toml:1–57`, `D/src-tauri/Cargo.toml:1–24` | Dokuz üyeli Rust 2024 workspace, resolver 3. Tauri açıkça hariç, kendi manifesti ve kilidi var. Doğrudan `system-device-aula` bağımlılığı kullanıyor. Kök kontrolleri masaüstünü kapsamıyor. |
| `C/system-core/src/traits.rs:19–95,167–199`, `C/system-core/src/device.rs:48–81,97–108,133–194` | `HardwareDiscoveryProvider`, `HidTransport`, `DirectUsbTransport` ve `ProtocolCodec` kullanılabilir. `DeviceProfile` eşleşme, yetenek ve tanı sağlar. Statik ad/kimlik döndüren bu trait bir çalışma zamanı profil yükleyicisi veya komut yürütücüsü değil. `BusType` hem HID gibi arayüzü hem Bluetooth gibi bağlantıyı temsil ediyor. |
| `C/system-core/src/capability.rs:8–32,57–102,119–153`, `C/system-core/src/telemetry.rs:8–79` | `Capability::Custom` genişletilebilir. Destek, desteklenmeme, erişim reddi ve belirsizlik ayrılıyor. Ölçülmüş, tahmini, önbellekte, doğrulanmamış ve kullanılamaz değerlerin anlamları korunmalı. |
| `C/system-discovery/src/lib.rs:10–16,29–85,107–141`, `C/system-discovery/src/usb.rs:9–67` | `WindowsHardwareDiscovery` USB, HID, ses ve Bluetooth kaynaklarını çağırıp kayıt defteriyle zenginleştiriyor. `discover_all` alt sistem hatasını günlüğe yazıp devam ediyor. `correlate_topology` kapsayıcı yoksa VID/PID’ye düşüyor. İki özdeş cihaz birleşebilir. Ses ve CPU türleri de keşiften yeniden dışa açılmış. |
| `W/setupapi.rs:30–82,343–373,556–567` | `enumerate_bluetooth_devices` mevcut BTH, BTHENUM ve BTHLE PnP düğümlerini topluyor. Adres özelliğini ve uygun türde 0–100 pil baytını arıyor, `connected: None` bırakıyor. Özellik yokluğu pilin bittiğini göstermez. Kısmi tarama hatası boş liste gibi görünebilir. WinRT tarama, eşleme, GATT istemcisi ve RFCOMM oturumu bulunmadı. |
| `W/raii.rs:17–106`, `W/hid.rs:49–119,139–252,262–380,525–548`, `C/system-transport/src/windows_hid.rs:27–81,125–191` | RAII, sorgu/okuma/yazma açılışları, zaman sınırlı overlapped giriş ve iptal var. `HidD_GetFeature/SetFeature` eşzamanlı. Giriş okumasının zaman aşımı garantisi bunlara taşınamaz. HIDAPI ile yeniden üretilen tanımlayıcı ayrı işaretleniyor. |
| `W/usb.rs:74–108`, `W/winusb.rs:83–125,194–216,313–386`, `C/system-transport/src/windows_winusb.rs:14–76` | Hub topolojisi ve ham tanımlayıcı denemesi ile WinUSB kontrol/boru aktarımı ayrı. Uyumlu sürücünün bağlı olması gerekir. Bluetooth keşfi için bu yol kullanılmamalı. |
| `C/system-devices/src/registry.rs:26–63`, `C/system-devices/src/aula_f87.rs:4–44,46–121`, `C/system-devices/src/gamepower_ultima.rs:6–57,60–137` | `DeviceRegistry` iki yerleşik profilden ilk eşleşeni alıyor ve mevcut erişim reddini koruyor. AULA profili kablo ve alıcı adaylarını, ULTIMA ayrıca Bluetooth kimliği veya adını kullanıyor. AULA’nın genel profilindeki tahminler ile çalışan oturumun doğrulanmış yetenekleri farklı kaynaklarda. Fare denetleyicisi bulunmadı. |
| `D/src-tauri/src/main.rs:1–5`, `D/src-tauri/src/lib.rs:13–35,46–94,101–178,182–250` | Tauri `AppState` tek `AulaService` tutuyor. `spawn_blocking` ve üç saniyelik arka plan `refresh/poll` döngüsü, durum imzası değişince `aula://state-changed` yayımlıyor. Genel seçim veya çoklu oturum API’si yok. |
| `D/package.json:5–26`, `D/vite.config.ts:4–14`, `D/src/api/client.ts:1–39`, `D/src/types/aula.ts:32–102,211–268`, `D/src/App.tsx:68–163,365–440` | React, TypeScript, Vite ve Tauri IPC. Revizyonlu durum, yerel taslak ve bölümler var. İstemci tipleri, komut adları ve tuş düzeni AULA’ya bağlı. Statik bölümler, yeteneklerden üretilecek arayüz için örnek. |

### Araştırma araçları ve kapsam

- **Kod.** `C/system-protocol/src/hid_descriptor.rs:51–108`, `C/system-protocol/src/usb_descriptor.rs:16–177` ve `C/system-protocol/src/packet.rs:6–145` alanları, raporları ve Windows tampon gözlemlerini ayrıştırıyor. `C/system-protocol/src/research.rs:18–43,131–206,310–394,602–647` oturum karşılaştırması, değişen baytlar, istek/yanıt ve sağlama toplamı adayları sunuyor. Korelasyon bir hipotezdir.
- **Kod.** `C/system-protocol/src/usbpcap.rs:133–140,254–270,470–499,810–837` klasik USBPcap dosyalarını işler. `C/system-diagnostics/src/research.rs:82–145,317–355,585–686,757–828` araç tespiti, TShark, içe aktarma ve kontrollü yoklama içerir. `C/system-diagnostics/src/hid_diag.rs:218–284` ve `C/system-cli/src/cli.rs:209–264` uyarınca monitör başta rapor isteyebilir. `--no-probe` bile hassas giriş toplama riskini kaldırmaz.
- **Kod.** `C/system-cli/src/cli.rs:18–47,108–159,301–315` ve `C/system-cli/src/main.rs:908–958` komut ağacını ve WinUSB yazma onayını tanımlar. `C/system-diagnostics/src/winusb_diag.rs:54–96` istek içindeki yazmayı yapabilir. CLI bayrağı kütüphane genelinde yetki oluşturmuyor. Bu işlevler son kullanıcı IPC’sine açılmamalı.
- **Belgeler.** `AGENTS.md` bölüm 1–7, `docs/architecture.md:110–184` ve `docs/security-and-privileges.md:13–31,59` katman, asgari yetki, kanıt ve test hedeflerini koyuyor. `docs/roadmap.md:48–132` daha geniş sistem yönetimi ve ileride GUI öngörüyor. Bugünkü yerel GUI bu çizelgenin önünde. `docs/phase2-kernel-feasibility.md:7–20` ve mevcut görev kapsamında çekirdek sürücüsüne gerekçe yok.

## 3. Korunacak davranışlar ve düzeltilmesi gereken sınırlar

### Kablolu AULA

**Kod ve kayıt.** `research/devices/aula-f87/README.md:26–65,82–133,137–164` ile `research/devices/aula-f87/PROGRESS.md:35–52` daha önceki kablolu deneyleri bildiriyor. USB `258A:010C` bir adaydır. `A/session.rs:103–135,226–283,317–370` arayüz 1, kullanım sayfası `FF00`, kullanım 1 ve 6/520 bayt Feature uzunluklarını ayırıyor. `A/protocol/wired_520.rs:29–55,110–154,416–461` başlık, uzunluk ve varyant denetimi yapıyor. `A/session.rs:973–1000` F87 Pro dışında canlı yapılandırmayı durduruyor. Alıcı `3554:FA09` ve Bluetooth yerel deneyde doğrulanmamış. Aynı isimdeki F87, Pro ve farklı revizyonların kapsamı ayrı tutulmalı.

| Korunacak işlev | Uygulama kanıtı ve sınır |
|---|---|
| Kimlik, yetenek başına kanıt, yeniden bağlanma | `A/model.rs:36–88,424–440`, `A/capability.rs:25–175,209–269`, `A/session.rs:620–647,733–754`. On iki tablolu özellik ve ayrı kimlik denetimi var. Tablodaki `bcd_device` kısıtları boş. İki Pro parmak izi tek varyanta indirgeniyor. Önceki tek canlı revizyon kaydı ikincisi için eşdeğer kanıt sayılmamalı. |
| RGB efekt, palet, yan ışık, tuş başına renk, normal/Fn katmanı, makro, debounce, uyku | `A/layout.rs:71–233`, `A/protocol/wired_520.rs:44–52,729–746,853–896,1091–1108,1167–1185`, `A/session.rs:1438–1594,1655–2081`. 87 tuşlu eşleme, korunan alanlar, sayfa bazında oku–değiştir–yaz, değişmeyeni atlama, geri okuma ve yedekleme korunmalı. Makro tablosu 8 × 512 bayt. Her modda destek çıkarımı yapılmamalı. |
| Geçici aydınlatma ve ses eşzamanlama | `W/audio.rs:39–52,246–258,380–401,483–507`, `W/telemetry.rs:15–69`, `A/reactive.rs:8–98`, `A/session.rs:2426–2505`. WASAPI varsayılan çıkışı veya CPU örneği tuş renklerine çevriliyor. Akış geçici Feature gönderiyor, kopmada ve tekrarlı hatada duruyor. Kullanıcı başlatmalı, ses saklanmamalı. |
| Güvenli iş akışı | `A/command.rs:81–159`, `A/session.rs:1096–1159` ve `D/src/sections/LightingSection.tsx:85–89,256–328`. Parametre, yetenek, salt okuma, kalıcı onay ve plan kontrolleri var. `PreviewLighting` kalıcı, `PreviewPerKey` geçici sınıfta. Etkiyi düğme adından çıkarmayın. |
| Yerel profiller ve geri yükleme | `A/storage.rs:28–56,101–158,162–196,218–257`, `A/session.rs:1595–1617,2082–2141`. `%APPDATA%/SystemCore/aula` altında JSON, geçici dosya ve yeniden adlandırma, içe aktarımda `CachedLocal`. Uygulama profili ile cihaz yedeği ayrı kalmalı. |

**Öncelikli açıklar**

- `D/README.md:24–28` kilit açılmadan sıfır HID yazması iddia ediyor. `A/session.rs:450–461,883–915,1258–1286,1293–1328` otomatik kimlik sorgusunda okuma/yazma kanalı açıp `SetFeature` ardından `GetFeature` kullanıyor. Bu kalıcı ayar yazıldığı anlamına gelmiyor. Ancak aygıta trafik gidiyor. `RefreshDevice` dalı da `1064–1084` içinde genel kuru çalışma dönüşünden önce çalışıyor. Gelecekte pasif tarama ve kuru çalışmada üretici istek sayısı sıfır olmalı.
- `A/session.rs:141–162,244–260` ilk USB aygıtını seçebiliyor, birden çok grup varsa hata veriyor. `733–743` aygıt değişimini denetlese de `620–647` yazma kilidini açıkça sıfırlamıyor. Her yeni oturum yeniden kilitlenmeli. Aynı VID/PID, ad veya tek başına boş kimlik eşitliği güven sağlamaz.
- `A/session.rs:599–603,1086–1094,1258–1286` iptal işaretine aynı durum kilidi üzerinden ulaşıyor ve ortak gönderici bazı hatalarda üç deneme yapıyor. Uzun I/O iptali geciktirebilir. Sonucu bilinmeyen kalıcı işlemi tekrarlamadan önce durumu doğrulayın.
- `A/session.rs:317–319,771–823` PnP pil değerini taşıyabilirken `A/capability.rs:398–403` Bluetooth pilini belirsiz tutuyor. Kaynak, güncellik ve ulaşılabilirliği aynı değerlendirmeden üretin. `A/session.rs:707–726,2362–2376` nominal USB hızını tahmin, sürüm bilgisini not olarak ayırıyor. Bunlar gerçek ölçüm veya doğrulanmış firmware sürümü sayılmamalı.

### Gamepower ULTIMA

**Kayıt ve kod.** `research/devices/gamepower-ultima/README.md:10–30,61–89,132–148` ile `C/system-devices/src/gamepower_ultima.rs:60–135,185–241` birlikte okunmalı. 2,4 GHz alıcıda pil belirsiz, kablolu modda desteklenmiyor, Bluetooth’ta ölçülmüş Windows değerine bağlı. USB hattındaki tanımlayıcı ile Windows rekonstrüksiyonunun farklılığı değerli regresyon örneği. Profil ve ses uç noktası keşfi mevcut. ULTIMA için AULA düzeyinde bir ayar oturumu veya genel kulaklık kontrol paneli gözlenmedi.

## 4. Gizlilik ve güvenlik

**Kapsam.** İzlenen dosyalar, ilgili izlenmeyen kaynaklar, iki erişilebilir Git ağacındaki benzersiz içerikler, yerel yakalama türleri ve üç mevcut EXE’de seçili ASCII/UTF-16LE göstergeleri incelendi. Gerçek aygıt ve kullanıcı değerleri aşağıda verilmemiştir. Dış depolar, forklar, silinmiş erişilemez nesneler, CI kayıtları ve tüm ikili kodlamalar kapsam dışı. Eşleşme bulunmaması temizlik garantisi vermez.

| Öncelik | Yer ve bulgu | Önerilen işlem |
|---|---|---|
| Yayından önce | `research/devices/gamepower-ultima/README.md:14,16,40,42–44,136,188` içinde seri, yerel hub/topoloji, sürücü/kapsayıcı ve ses ucu kimlikleri. Önceki `7cd707c` sürümünde özellikle 20–21 ve 64. `93c2c20` içinde seri bilgisi hâlâ var. | Seri ve örneğe bağlı alanları çıkartın. Donanım sınıfı ve rapor karşılaştırmalarını koruyun. Geçmiş riski depo sahibinin ayrı kararıdır. Yeni commit geçmişi temizlemez. |
| Yayından önce | `research/devices/aula-f87/README.md:36–38,149–150` yerel topoloji, kapsayıcı, yedek adı ve kişisel mutlak yol içeriyor. `research/devices/aula-f87/fixtures/wired_258a_010c_descriptors.json:12–16` içindeki örnek bilgileri ve `C/system-device-aula/tests/aula_pipeline.rs:167,1172` kapsayıcısı örtüşüyor. AULA seri alanı bu kayıtta boş. | Veriyi kökteki araştırma dizininde tutun, fiziksel kimlikleri açıkça sentetik ve tutarlı test değerlerine dönüştürün. Eski yedek adlarını çıkarın. |
| İnceleme | `C/system-devices/src/gamepower_ultima.rs:241` Bluetooth adresi biçiminde test girdisi içeriyor. `C/system-core/src/device.rs:333–340` örnek PnP dizgileri içeriyor. Gerçek Bluetooth adresi olduğu doğrulanmadı. Araştırma notlarındaki hizmet UUID’si MAC adresi değildir. | Kaynağı belirsiz test kimliklerini sentetikleştirin. Standart hizmet UUID, sınıf GUID ve USB endpoint adreslerini aygıt seri numarası olarak işaretlemeyin. |
| Yayından önce | `D/src-tauri/target/release/aula-desktop-tauri.exe` içinde gerçek yerel kullanıcı profili yoluyla eşleşme, proje ve Cargo kaynak yolları, PDB işareti var. İki debug EXE’de de kullanıcı dizini göstergesi var. Aranan belirli seri ve kapsayıcı örnekleri release içinde düz metin olarak bulunmadı. | Var olan ikiliyi yayımlamayın. Nötr dizinli temiz yayın ortamı, [Rust yol eşleme](https://doc.rust-lang.org/rustc/remap-source-paths.html), ayrı özel simge deposu ve son EXE/kurucu/JS/kaynak haritası taraması kullanın. PDB işareti tek başına gömülü PDB kanıtı değildir. |
| Yayından önce | `.gitignore:1–24` kök hedefini ve yakalamaları dışlıyor. İç içe hedefler, `node_modules`, `dist`, Tauri `gen` ve ortam dosyaları için kapsam yetersiz. `git ls-files --others --exclude-standard` içinde yaklaşık 9.900 iç hedef ve 6.000 bağımlılık dosyası görüldü. | Toplu ekleme yapmayın. Önce dışlama kurallarını genişletip kaynak, ikon, manifest, kilit ve temiz fixture listesini ayrı inceleyin. |
| Paylaşım engeli | `captures/` altında 10 JSON, iki PCAP ve ikili/hex dosyaları var. Bazı JSON’larda aygıt yolları, seri, kapsayıcı, örnek kimliği ve paket alanları bulundu. `C/system-diagnostics/src/hid_diag.rs:29–60,117–128,546–560` tam kimlik ve izleme verisi taşıyabiliyor. | Ham trafiği paylaşmayın. Tuşlar, makrolar, başka cihazlar ve eşleme trafiği içerebileceğini varsayın. Tüm paket gövdelerini dışlayın. |

**Gizli bilgiler.** İncelenen ağaçlarda izlenen `.env` dosyası, açıkça doğrulanmış API anahtarı, parola, özel imzalama anahtarı, eşleme PIN’i ya da Bluetooth bağ anahtarı saptanmadı. Gerçek kişisel aygıt adı da doğrulanmadı. Görünen ad kullanıcı tarafından değiştirilebildiğinden özel kabul edilmeli. Sistem eşleme sırlarını uygulama okumamalı. Bir sır daha sonra bulunursa önce iptal ve yenileme, ardından geçmiş ve yayın kopyalarının kapsam incelemesi gerekir. Bu çalışmada geçmişe müdahale edilmedi.

**Tanı ve IPC riski.** `A/capability.rs:797` redaksiyondan söz ediyor. Buna karşın `A/session.rs:2325–2358` tüm özet, oturum ve denetim ayrıntısını kopyalıyor. `A/model.rs:130–154,416–432` yol, seri, kapsayıcı ve serbest metin içeriyor. `D/src-tauri/src/lib.rs:165–178,219–225` bunları JSON’a ve pencereye aktarabiliyor. `A/session.rs:255–260` hatası bile grup anahtarlarını içerebilir. Ham DTO’yu sonradan düzenli ifadeyle temizlemek yerine yalnız izinli alanlardan yeni çıktı oluşturun. Cihaz metinlerini uzunluk sınırlı düz metin gösterin. HTML, dosya adı, komut veya yönlendirme olarak kullanmayın.

**Güven sınırı.** `D/src-tauri/tauri.conf.json:24–26` yerel CSP, `D/src-tauri/capabilities/default.json:1–7` ana pencere için `core:default` tanımlıyor. [Tauri izin belgelerine](https://v2.tauri.app/security/capabilities/) göre uygulamada kaydedilen özel komutlar varsayılan olarak tüm pencerelere açık olabilir. `D/src-tauri/build.rs:1–3` yalnız standart derlemeyi çağırıyor. İzinleri pencere ve komut bazında daraltın. `D/src-tauri/src/lib.rs:116–122` ve `A/session.rs:2315–2322` istemci profilini doğrudan etkinleştiriyor. Kaynak etiketini Rust yeniden üretmeli. `A/storage.rs:179–196` yedek köken etiketine bakıyor, `A/session.rs:2082–2115` bazı sayfaları sonrakiler doğrulanmadan uygulayabiliyor. Güvenilir yedek için tüm sayfaları önceden doğrulama, hedef bağlama ve bütünlük denetimi gerekiyor.

| Veri bölgesi | Kalacak içerik | Dışarıda tutulacaklar |
|---|---|---|
| Açık `research/devices/<model>/` | VID/PID ve kaynağı, genel model, mod, sınıf, standart UUID, doğrulanmış ortak üretici UUID’si, rapor biçimi, ayıklanmış descriptor, sentetik örnek, tarihli olumlu/olumsuz sonuç, kaynak ve lisans | MAC, seri, gerçek PnP yolu, container, eşleme, kişisel ad, özgün yedek, ham trafik. Nadir birleşik parmak izleri de gözden geçirilmeli. |
| Git dışında yerel geliştirme | `.local/`, `captures/`, `exports/`, `.env.local` için dışlama önerisi. Erişim sınırlı, kısa ömürlü deney verisi. Örnek ortam dosyası yalnız boş alanlarla. | Gerçek sırlar, imzalama anahtarları ve özel yakalamalar depoya, issue’ya veya AI girdisine taşınmaz. Git dışlaması erişim denetimi sağlamaz. |
| `%LOCALAPPDATA%/SystemCore/` | Yerel seçim bağları, tercihler, profiller, korumalı yedekler, süreli tanılar. Kullanıcıya özel izinler, gerekirse [kullanıcı kapsamlı DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata). | Dolaşan profil ve ortak geçici dizine sessiz düşüş yok. Makro metni, ses veya sürekli tuş günlüğü tanıya girmez. Aynı kullanıcı yetkisiyle çalışan zararlı yazılıma karşı tam koruma varsayılmaz. |

## 5. Windows ve Bluetooth araştırması

### Taşıma, erişim ve gözlem

**Dış kaynak.** [Microsoft Bluetooth genel görünümü](https://learn.microsoft.com/en-us/windows/win32/bluetooth/about-bluetooth), [HID taşıma sürücüleri](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/hid-transports) ve [Windows 11 profil tablosu](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/general-bluetooth-support-in-windows/) aşağıdaki ayrımı destekliyor.

| Yol | Windows üzerinden gözlenebilenler | Uygulama sınırı |
|---|---|---|
| Classic BR/EDR | `BluetoothDevice`, eşleme, SDP ve işletim sisteminin sunduğu Bluetooth HID koleksiyonları. [RFCOMM](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/send-or-receive-files-with-rfcomm) ayrıca ilan edilen hizmet için olası. | Klavye profilinden otomatik seri kanal çıkmaz. RFCOMM yalnız belgelenmiş ayrı hizmet ve protokol varsa sonraki aşama. |
| BLE | `BluetoothLEDevice`, erişilebilen GATT hizmetleri, karakteristikler, özellik bayrakları, tanımlayıcılar. HOGP, HID’nin GATT üzerinden taşınmasıdır. | HID hizmeti `1812` Windows tarafından yönetilebilir. Rapor haritası veya özel kanalın uygulamaya açık olduğu varsayılmaz. Okuma/yazma bayrağı komut anlamını veya izni kanıtlamaz. |
| HID ve alıcı | Windows HIDClass aynı aygıttan çeşitli üst düzey koleksiyonlar (TLC) sunabilir. 2,4 GHz özel alıcı ana bilgisayara USB olarak görünebilir. | HID görüldüğünde alttaki bağlantıyı ayrıca belirleyin. Alıcı, Classic ve BLE için ayrı kanıt isteyin. USB protokolünü başka moda göndermeyin. |

**Seçim ve eşleme.** [DeviceWatcher](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/enumerate-devices) ile Classic ve LE için ayrı eşlenmiş/eşlenmemiş seçiciler kullanın. AssociationEndpoint olaylarını PnP görünümleriyle ilişkilendirin. LE reklamı yalnız adaydır. İsmi, pil hizmetini veya klavye simgesini tek başına kimlik saymayın. [Windows eşleme akışı](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/pair-devices) kullanıcı etkileşimi isteyebilir. İlk sürümde Windows Ayarları’na yönlendirme ve geri dönünce yeniden keşif en basit yol. Otomatik eşleme kaldırma veya PIN kaydı yok.

**Masaüstü erişimi.** [Microsoft Bluetooth SSS](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/bluetooth-dev-faq) Win32’den WinRT kullanımını destekliyor. [Masaüstü API koşulları](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/winrt-apis-desktop-apps) ve [GATT istemci rehberi](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/gatt-client) dikkate alınmalı. Paketli Windows uygulamasının manifest beyanı, Tauri pencere izni ve paketsiz NSIS süreci farklı katmanlar. Hedef paketsiz süreçte `FromIdAsync` çağrısını olası onay için UI iş parçacığında başlatıp beklemeyi asenkron yürütün. COM/WinRT başlatma ve pencere ilişkisini gerçek dağıtımda sınayın.

**GATT akışı.** Kullanıcı seçtikten sonra `GetGattServicesAsync` → `GetCharacteristicsAsync` → gerekliyse tanımlayıcı bilgisi. İlk görüntü için önbelleği etiketleyin. Nesne oluşturma bağlantı garantisi vermez. Önbelleksiz keşif bağlantı başlatabilir ve bekleyen bağlantı her zaman iptal edilemez. [İletişim durumunu](https://learn.microsoft.com/en-us/uwp/api/windows.devices.bluetooth.genericattributeprofile.gattcommunicationstatus) başarı, erişim reddi, erişilememe ve protokol hatası olarak saklayın. Bildirim aboneliği CCCD yazabilir. Pasif keşfe dahil etmeyin.

**Pil örneği.** [Bluetooth SIG atamaları](https://www.bluetooth.com/wp-content/uploads/Files/Specification/Assigned_Numbers.pdf) ve [Battery Service 1.1](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/BAS_v1.1/out/en/index-en.html) uyarınca `180F` içindeki `2A19` için okuma izni, başarılı yanıt, bir bayt ve 0–100 aralığı aranır. Sıfır geçerli ölçümdür. Birden fazla pil varsa kaynağı ayrı gösterin. PnP değerinin gözlendiği an donanımın örnekleme anı olmayabilir. Çelişkili kaynakları ortalamayın. Yüzdeden şarj durumunu türetmeyin. Standart sürüm karakteristiği erişilirse yalnız bildirilmiş sürümü gösterin.

**HID sınırı.** [Windows’un özel açtığı koleksiyonlar](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/top-level-collections-opened-by-windows-for-system-use) arasında Generic Desktop klavye ve fare bulunur. [Microsoft’un önerdiği ayrı üretici TLC’si](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/keyboard-and-mouse-hid-client-drivers) erişilebilir olabilir. Metadata sorgusu, akış ve Feature erişimini ayrı test edin. Başka yazılım kanalı kullanıyorsa meşgul durumunu gösterin. Yönetici olmak kesin çözüm sağlamaz. [Preparsed data](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/obtaining-preparsed-data) koleksiyonun opak gösterimidir. [HIDAPI’nin Windows rekonstrüksiyonu](https://github.com/libusb/hidapi/blob/master/windows/hidapi_descriptor_reconstruct.c) ile ham hat baytlarını ayrı kanıt türü sayın. Tanımlayıcı alan ve uzunluk verir, üretici işleminin etkisini açıklamaz.

**Yakalama.** Uygulamanın kendi onaylı alışverişi, erişilebilir bir giriş akışı ve başka bir programın iletişimini izleme üç ayrı işlemdir. Normal EXE üçüncüsünü genel olarak göremez. Laboratuvarda yalnız sahibinin izinli cihazında [Microsoft BTVS](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/testing-btp-tools-btvs) ile HCI izleri ve Wireshark değerlendirilebilir. Ek kurulum/izin gerekebilir. HCI izi havadaki tüm paketleri veya çözülebilir üretici içeriğini garanti etmez. USBPcap USB trafiğine yöneliktir. Bütün bunlar isteğe bağlı geliştirici araçlarıdır.

### Karşılaştırılan projeler

| Birincil kaynak | Doğrulanabilen uyum ve lisans | SystemCore kararı |
|---|---|---|
| [HIDAPI](https://github.com/libusb/hidapi), [C lisansı](https://github.com/libusb/hidapi/blob/master/LICENSE.txt), [Rust 2.6.7](https://docs.rs/crate/hidapi/2.6.7) | Windows USB/Bluetooth HID. Yerel Rust paket manifesti MIT. C tarafında GPLv3, BSD tarzı veya özgün HIDAPI seçeneği. | Mevcut yolu koruyun, paketlenen backend ve lisans bildirimini kaydedin. GATT istemcisi veya özel erişimi aşma aracı sağlamaz. |
| [btleplug kapsamı](https://github.com/deviceplug/btleplug), [manifest](https://github.com/deviceplug/btleplug/blob/master/Cargo.toml), [lisans](https://github.com/deviceplug/btleplug/blob/master/LICENSE.md) | Windows destekli asenkron BLE, Classic yok. Manifest MIT/Apache-2.0/BSD-3-Clause bildiriyor. Windows tarafı aynı `windows` 0.62 ailesini kullanıyor. | Windows önceliği, eşleme ve PnP korelasyonu nedeniyle doğrudan WinRT seçin. Çok platform ihtiyacı doğarsa deneyin. |
| [OpenRGB](https://openrgb.org/), [aygıt listesi](https://openrgb.org/devices_pipeline.html) | GPLv2, aygıt bazlı RGB denetleyicileri. İncelenen listeden F87 Pro Bluetooth desteği doğrulanamadı. | Bölge ve efekt modelini inceleyin. Kod veya zorunlu hizmet bağımlılığı almayın. |
| [SignalRGB eklentileri](https://docs.signalrgb.com/developer/plugins/), [kullanım koşulları](https://signalrgb.com/terms/) | Belgelenen JS eklentileri USB HID/Raw USB odaklı. Platform koşulları kısıtlı, genel açık kaynak yeniden kullanım hakkı doğrulanmadı. | Yalnız yayımlanmış kavramlar. Ürünü, eklentilerini veya protokol kodunu kopyalamayın. Genel BLE desteği çıkarmayın. |
| [QMK Raw HID](https://docs.qmk.fm/features/rawhid), [firmware lisansları](https://github.com/qmk/qmk_firmware) | Raw HID uyumlu firmware ve etkin arayüz gerektiriyor. Ana depo GPL-2.0 bildiriyor, bileşen koşulları kontrol edilmeli. | Uyumlu bir cihaz için başvuru kaynağı. Rastgele klavyede veya kablosuz modda varsaymayın. Firmware değiştirmeyin. |
| [VIA tanımı](https://www.caniusevia.com/docs/specification/), [firmware hazırlığı](https://www.caniusevia.com/docs/configuring_qmk/), [uygulama lisansı](https://github.com/the-via/app/blob/main/package.json) | Uygulama GPL-3.0. JSON USB kimliği ve düzen tarif eder. Firmware tarafında VIA desteği gerekir. Ayrı tanım dosyalarının lisansı ayrıca incelenmeli. | Veri ile uygulamayı ayırma örneği. JSON yüklemek klavyeye VIA veya Bluetooth protokolü kazandırmaz. |

Bunlar belgelerden doğrulanan kapsam sınırlarıdır. Bu sistemde üçüncü taraf yazılımlarla donanım uyumu denenmedi. Kaynakları koda dönüştürmeden önce kesin sürüm, dosya lisansı, atıf ve yeniden dağıtım koşullarını kaydedin.

## 6. Otomatik analiz için fizibilite matrisi

Aşağıdaki sınıflar hedef ürünü tarif ediyor. `O` standart kullanıcının EXE’siyle, belirtilen önkoşul sağlanınca otomatik. `K` önceden bilinen ve doğrulanmış protokol gerekli. `B` üretici belgesi veya izinli karşılaştırmalı kayıt gerekli. `İ` insan veya fiziksel doğrulama gerekli. `S` Windows’tan genel erişim kısıtlı ya da ürün kapsamında kapalı.

| İşlem | Sınıf | Koşul ve dürüst çıktı |
|---|---|---|
| Mevcut PnP cihazları, eşlenmiş adaylar, yayımdaki LE aygıtları | O | Radyo, sürücü, izin ve görünürlük yeterliyse listele. Uyuyan veya yayın yapmayan cihazı garanti etme. |
| Klavyeyi seçme, PIN/onay, iki özdeş cihazı ayırma | İ | Windows ve kullanıcı seçer. Belirsizliği ad benzerliğiyle çözme. |
| Classic/LE/HID ilişkilendirme, erişilebilir GATT şeması ve HID yetenekleri | O / S | Kısmi sonuç geçerli. Eksik düğümü veya erişim reddini ayrı raporla. |
| Pil, cihaz bilgisi, önbellek yaşı | O | Yalnız doğru standart alan, biçim ve geçerli sonuç. Hatalı veya kısıtlı durumda değer yok. |
| Bilinen imzaya aday atama, taslak yerel profil, tekrar keşif | O | Çevrimdışı katalog yeterli. Hatırlama güven veya yazma yetkisi vermez. |
| Üretici kimlik sorgusu, özel pil veya ayar okuma | K | Yalnız önceden güvenli olduğu kanıtlanmış sorgu, doğru uç ve mod. Sorgunun kendisi bir gönderim olabilir. |
| RGB, geçici ses akışı, makro, Fn katmanı, uyku veya tuş ataması | K + İ | Her eylem için ayrı doğrulama ve uygun kanal. RGB desteği sürekli akış ya da kalıcı kayıt garantisi vermez. |
| Bilinmeyen komut, adresleme, sıra, zamanlama, sağlama toplamı | B + İ | Kontrollü deney ve bağımsız doğrulama gerekir. Bazı protokoller bu verilerle de çözülemeyebilir. |
| Genel klavye girişine özel erişim, diğer yazılımın trafiği, ham radyo kaydı | S | Kullanıcı uygulamasında garanti edilemez. Standart girişe müdahale veya sürücü değiştirme yok. |
| Firmware sürümü / güncelleme | O veya K / S | Okunabilir sürüm metni gösterilebilir. Güncelleme, bootloader ve belirsiz bakım komutları kapsam dışı. |

### Karar algoritması

1. **Pasif başlangıç.** İşletim sisteminin sunduğu envanteri topla. Uygulama üretici raporu, özel GATT okuması/yazması, abonelik, HID giriş dinlemesi veya deneme komutu başlatmaz. Windows’un kendi eşleme ve bağlantı trafiği ayrıca değerlendirilir.
2. **Seçili hedefin standart incelemesi.** Açık seçimden sonra yalnız bu hedef için standart hizmet keşfi ve izin listedeki anlamı bilinen okumalar. İlan edilen tüm karakteristikleri okumayın. İzin reddi, eksik metadata veya erişilemeyen hizmet anlamlı bir sonuçtur.
3. **Kural eşleştirmesi.** Önce taşıma, arayüz sınıfı, kimlik kaynağı ve yasak çakışmaları denetle. Sonra varsa VID/PID, üretici kaynağı, TLC kullanım çifti, rapor türü/ID/uzunluk, aynı kaynaktan normalleştirilmiş descriptor özeti, hizmet/karakteristik kümesi ve revizyonu karşılaştır. Salt ad yalnız sıralama ipucu. Eksik zorunlu alan, çelişki veya eşit aday varsa otomatik üretici erişimi sıfır. İlk eşleşeni seçme.
4. **Kanıt ayrımı.** `unmatched → candidate → matched` katalog sonucudur. `verified` yalnız eylem bazında, geçerli oturumda verilir. Katalog tek başına güven kaynağı olamaz. İlk kimlik sorgusunun güvenliği, yanıtı almadan önce bağımsız olarak kanıtlanmalı. Paylaşılan bir VID/PID ailesinde bu sağlanamıyorsa sorgu kapalı kalır.
5. **İsteğe bağlı öğrenme.** Kullanıcı yalnız cihazdaki belgelenmiş bir ayarı değiştirir. Uygulama izinli standart gözlemlerde önce/sonra farkını yerelde gösterir. Geliştirici gerekirse ayrı laboratuvarda tek değişkenli A–B–A kayıtları karşılaştırır. Hipotez, ters örnek ve başarısız deneyi kaydeder. Otomatik yeniden oynatma, komut tarama veya buluta yükleme yok.

## 7. Önerilen nihai mimari

**Öneri.** Modüler tek süreç, tek güven kararı ve iki ince istemci. Yeni temel parça `system-app` adlı Rust kütüphanesi. Platform ve taşıma sınırları korunur. Aşağıdaki oklar kullanma yönünü gösterir. Kesikli ok veri girdisidir.

```mermaid
flowchart TD
  UI[React ve Tauri IPC] --> APP[system-app]
  CLI[CLI ürün komutları] --> APP
  DEV[CLI araştırma komutları] --> DIAG[system-diagnostics]
  APP --> DISC[system-discovery]
  APP --> REG[system-devices]
  APP --> SAFE[Oturum ve komut politikası]
  APP --> LOCAL[Yerel JSON deposu]
  APP --> DIAG
  CAT[Doğrulanmış profil kataloğu] -.-> REG
  SAFE --> AD[Derlenmiş adaptör]
  AD --> CODEC[system-protocol ve modele özgü kodek]
  SAFE --> TR[system-transport]
  DIAG --> DISC
  DIAG --> TR
  DISC --> WIN[system-platform-windows]
  TR --> WIN
  REG --> CORE[system-core]
  CODEC --> CORE
  WIN --> CORE
  TR --> CORE
```

**Geçiş sırası.** Bugün keşif kayıt defterini çağırıyor. Önce ham keşif sonucunu ayrıca sunun, zenginleştirmeyi `system-app` bileşim noktasına taşıyın. Eski CLI görünümünü uyumluluk katmanında üretin. `system-devices` kayıtları hedef keşfe bağımlı olmasın. `system-device-aula` bugün keşif ve taşıma çağırdığından ilk aşamada `AulaService` etrafında geçici köprü kullanın. Bu köprü yalnız açıkça seçilen ve bağlanan tek hedefi görmeli. Küresel otomatik sorgusunu genel taramada çalıştırmayın. Taşıma yetkisini sırasıyla ortak kapıya alın. İki paralel yürütücü aynı kanala yazmamalı.

**Çalışma zamanı.** İzleyici olayları → ham düğümler → fiziksel aday ve uçlar → kullanıcının seçimi → izinli standart inceleme → katalog kararı → oturum kanıtı → yetenek görünümü → tipli kullanıcı niyeti → Rust politika kontrolü → adaptör planı → sınırlandırılmış aktarım → sonuç ve yeni revizyon. Araştırma araçlarından çalışma zamanı güvenine doğrudan yol yok.

**Yaşam döngüsü.** Görüldü → seçildi → gerekiyorsa Windows’ta eşlendi → inceleniyor → sınırlı veya doğrulanmış → bağlantı kesildi. Hedef başına tek seri işlem kuyruğu ve monoton oturum nesli kullanın. İzleyici olaylarını birleştirin, gerektiğinde seyrek yeniden tarayın. Uykudan dönüş, çıkarma, mod ya da kanal değişiminde nesli artırın, izinleri kilitleyin, akışı durdurun, abonelik ve tanıtıcıları bırakın. Eski asenkron sonuçları yok sayın. Yalnız seçili aygıt için sınırlı ve artan beklemeyle tekrar deneyin. Çevrimdışı profili göstermek yazmayı yeniden başlatmaz.

**Komut politikası.** Arayüz tipli niyet gönderir. Rust hedef, oturum, revizyon, yetenek, risk sınıfı, parametre sınırı ve kanıtı yeniden hesaplar. Kuru çalışma yalnız eldeki verilerden plan üretir. Eksik durum için “önce onaylı okuma gerekli” der. Standart okuma, bilinen aktif sorgu, geçici yazma ve kalıcı yazma ayrı yetkilerdir. Bilinmeyen hedefte ilk ikisinden yalnız standart okuma mümkün. Kalıcı değişiklik için güncel fark, hedef ve planla sınırlı tek kullanımlık onay, yedek, izinli alanlar, geri okuma ve hata kaydı gerekir. Kullanıcı onayı doğrulanmamış komutu açamaz.

I/O kilidinden bağımsız iptal sinyali kullanın. Süresi dolan çağrı dönmediyse kanalı meşgul tutun, geç gelen sonucu yayımlamayın, paralel tekrar başlatmayın. Yazma sonucu belirsizse yeniden okuyana kadar durun. Çok sayfalı işlemlerde kısmi başarıyı bildirin. Geri yükleme de ayrı onaylı bir yazmadır. Geçici akışta son kareyi tutun, eskileri atın, ayar işleminden önce durdurun. Protokolün güvenle desteklediği hız ölçülmeden sabit yüksek yenileme vaat etmeyin.

## 8. Modül sözleşmeleri ve dizin tasarımı

Aşağıdaki şema hedeflenen yerleşimdir. Bu araştırma sırasında yeni modül veya şablon oluşturulmadı.

```text
apps/aula-desktop/                  Mevcut kabuk, geçişte dizin adı sabit
  src/features/{devices,keyboard,profiles,diagnostics}/
  src-tauri/                        IPC, pencere ve olaylar
crates/
  system-core/src/                  Kimlik türleri, yetenek, hata, telemetri
  system-platform-windows/src/      Mevcut Win32 ile bluetooth ve gatt bağları
  system-discovery/src/             Ham düğüm, ilişkilendirme ve değişiklikler
  system-transport/src/             HID, WinUSB, dar GATT erişimi ve taklitler
  system-protocol/src/              Ortak saf ayrıştırıcılar, araştırma analizi
  system-devices/src/               Katalog, aday ve kapsam değerlendirmesi
  system-device-aula/src/           AULA düzeni, kodek, doğrulayıcı, geçiş köprüsü
  system-app/src/                   Oturum, politika, eylem, depolama ve görünüm
  system-diagnostics/src/           Yerel araştırma ve ayrı paylaşım DTO’su
  system-cli/src/                   Ürün ve geliştirici komutlarının ayrımı
profiles/{schema,builtin}/          İncelenmiş model tanımları
research/devices/<model>/           README, kanıt özeti, temiz fixtures
templates/{profile,adapter}/        Sınırlı örnekler ve negatif testler
docs/   scripts/                    Rehberler, ortam kontrolü, iskelet üretimi
```

**Tasarım sözleşmeleri.** Aşağıdaki adlar öneridir. Mevcut tiplerle taşınabilen bilgi için ikinci bir alan modeli oluşturmayın.

| Sözleşme | Asgari alanlar ve değişmezler |
|---|---|
| `DeviceCandidate` ve `Endpoint` | Oturumluk opak kimlik, kategori, taşıma `Classic / LE / USB / Receiver / Unknown`, arayüz `HID / GATT / Audio`, ilişki kanıtı, eşleme ve erişim durumu. Yol ve WinRT tanıtıcısı yalnız backend’de. Bir fiziksel aygıtın birden fazla ucu olabilir. |
| `Fingerprint` ve `MatchResult` | Şema ve normalleştirme sürümü, kaynağı belirtilmiş model nitelikleri, zorunlu/çelişen gözlemler, tüm adaylar ve neden kodları. Bilinmeyen değer joker sayılmaz. Kişisel kimlik, model imzasının parçası olmaz. |
| `ProtocolProfile` | `schemaVersion, profileId, version, category, adapterId, transport, match, layoutRef, limits, evidenceRefs`. Desteklenen adaptör ve şema sürümü, boyut/derinlik sınırı, benzersiz kimlik, bilinmeyen alan reddi. Ham paket, yol, ifade, betik veya yetki yükselten alan yok. |
| `DeviceAdapter` | Gözlemleri değerlendirir, izinli niyeti planlar, yanıtı doğrular ve duruma dönüştürür. Doğrudan pencere, dosya veya sınırsız taşıma erişimi yok. `ProtocolCodec` saf kalır. Özgül paket biçimi adaptörde kalır. |
| `CapabilityDecision` | Ortak `CapabilityState` yanında eylem, etki, neden, parametre şeması, kanıt sınıfı ve oturum nesli. `TelemetryValue` ayrıca gözlem zamanı, kaynak ve tazelik taşır. Özelliğin varlığı, oturum izni ve değer üç farklı bilgidir. |
| `ActionRequest / Outcome` | Hedef, nesil, beklenen revizyon, eylem, doğrulanan parametreler, kuru çalışma, gerekiyorsa plan onayı. Sonuçta etki, gerçekleşen aşama, doğrulama, hata kodu ve yeni revizyon. Ham bayt veya serbest transfer IPC’si yok. |
| `DeviceBinding / UserPreset / Backup` | Ayrı sürümlü kayıtlar. Rastgele yerel kimlik ve korunan yeniden bulma ipuçları, tercih edilen profil, kullanıcı ayarları, yedek için model/mod/revizyon, sayfa kapsamı, bütünlük ve kaynak. Yedekler kullanıcı profili içe aktarımıyla oluşturulamaz. |
| `PublicDiagnostic` | Şema, uygulama sürümü, genel işletim sistemi ailesi, model düzeyi alanlar, izinli standart UUID ve rapor boyutları, neden kodları, rastgele dışa aktarım etiketi. Tanı metni, ham payload, kullanıcı adı, serbest hata ve kalıcı izleme kimliği yok. |

**Yeni cihaz derlemesiz eklenebilir mi?** Evet, yalnız yürütücüde bulunan davranışın sınırları içinde. Yerel imzasız JSON, görünüm, etiket, düzen ve standart okuma taslağıyla sınırlı kalır. İncelenmiş, imzası ve sürümü çevrimdışı doğrulanan paket aynı derlenmiş adaptörün zaten izin verdiği ailede eşleşme ekleyebilir. Paket politika sınırlarını genişletemez. İmza kaynağı doğrular, donanım uyumunu kanıtlamaz. İlk sürümde güvenilir katalog gömülü olsun. Harici güvenilir güncelleme altyapısı kurulana kadar yeni özel yetki için sürüm çıkarın. Yeni çerçeve, el sıkışma, şifreleme, taşıma veya yazma semantiği Rust adaptörü ve yeniden derleme ister. DLL/JS/WASM eklentilerini ilk sürümde dışarıda bırakın.

**Entegrasyon yaşam döngüsü.** Temiz örnek → aday profil → eşleşmeme testleri → çevrimdışı çözümleme → incelenmiş güvenli sorgu → gerçek cihazda kanıt → gerekiyorsa geri alınabilir işlem ve geri okuma → bağımsız inceleme → sürümlü katalog. Her kayıt model, mod, revizyon, kanal, işlem, tarih, yöntem, beklenen/gözlenen sonuç ve sınırlama içerir. Başarısız denemeler korunur. Mock sonucu donanım kanıtına yükselmez. Çelişki veya revizyon değişiminde ilgili işlem tekrar kilitlenir.

## 9. Son kullanıcı ve geliştirici yolculukları

### Kullanıcı

1. Kurulumdan sonra **Klavye ekle** ekranında eşlenmiş cihazlar görünür. Bluetooth kapalıysa ayar bağlantısı, liste boşsa uyandırma ve eşleme yönergesi sunulur. Başka cihazlar üzerinde otomatik üretici sorgusu başlamaz.
2. Kullanıcı klavyeyi seçer. Gerekirse Windows eşlemeyi tamamlar. İki aynı model ayırt edilemiyorsa kullanıcıdan diğerini geçici olarak kapatması istenir. Yanlış hedef riski varken gelişmiş denetimler kilitlidir.
3. Uygulama bağlantı türünü, erişilebilir verileri, eşleşme gerekçesini ve eksikleri gösterir. Örneğin **Bluetooth LE · Pil okunabiliyor · RGB için bu bağlantıda doğrulanmış protokol yok**. Pil erişimi yoksa yüzde yerine neden gösterilir.
4. Hazır profil yoksa genel klavye görünümü ve yerel tercih kaydı oluşturulur. Desteklenen düzen geldiyse tuş haritası gösterilir. Sisteme özgü profil yönetimi ile cihaz belleğine uygulama ayrı eylemlerdir.
5. Sonraki açılışta güvenilir biçimde ilişkilendirilebilen seçim yeniden bulunur. Bağ değişmiş veya belirsizse yeniden seçim istenir. **Unut** yerel eşlemeyi kaldırır, Windows eşlemesini otomatik silmez. Tanı dışa aktarımı önizlemeli ve isteğe bağlıdır.

### Geliştirme ortamı

**Kod ve yerel paket kanıtı.** `README.md:22–44` ve `D/README.md:5–21` başlangıç bilgisi veriyor. Tam masaüstü için aşağıdaki birleşik gereksinimleri belgeleyin. Bunlar son kullanıcı gereksinimleri değildir.

| Araç | Dayanak ve önerilen doğrulama |
|---|---|
| Rust ve Cargo | [Rust 1.85 ile Edition 2024](https://blog.rust-lang.org/2025/02/20/Rust-1.85.0/) geldi. `Cargo.lock:506–510` içindeki `time 0.3.55` yerel paket manifestinde Rust 1.88 istiyor. `D/src-tauri/Cargo.lock:2863–2867,2914–2918,3991–3995` içindeki `tauri 2.13.1`, `tauri-build 2.8.1` ve `wry 0.58.2` yerel manifestlerinde 1.92 istiyor. Tam proje için **en az 1.92 stable MSVC** hedefleyin. Bunlar bildirilen alt sınırlardır. En düşük çalışan sürüm derlemeyle ölçülmedi. CI’da başarıyla sınanan tam sürümü sabitleyin. |
| Windows araçları | `x86_64-pc-windows-msvc`, Rustup, rustfmt, Clippy, Microsoft C++ Build Tools içinde Desktop development with C++, uygun Windows SDK, WebView2 ve Git. [Tauri önkoşulları](https://v2.tauri.app/start/prerequisites/). Depoda sabit Visual Studio, SDK veya Git yama sürümü yok. Sürüm uydurmak yerine gerekli bileşenleri denetleyin. |
| Node ve npm | `D/package-lock.json:1170–1188,1848–1853,1975–1983,2020–2046` API 2.13.0, CLI 2.13.1, React 18.3.1, TypeScript 5.9.3, Vite 6.4.6. Vite motor aralığı `^18.0.0 veya ^20.0.0 veya >=22.0.0`. README 20+ diyor. [Node sürüm çizelgesinde](https://nodejs.org/en/about/previous-releases) 20 ömrünü tamamladı. **Node 24 LTS** ve beraberindeki npm önerilir. npm için sabit sürüm yok. Kilit biçimi 3. Yerel CLI kullanın. |
| Ek araştırma araçları | Klasik USBPcap dosyasında yerel ayrıştırıcı. Gerekirse TShark, USBPcap veya Bluetooth laboratuvarı için BTVS ve Wireshark. Normal geliştirme, uygulama veya ilk keşif için zorunlu değiller. |

**Önerilen dosyalar ve akış**

- `README.md` en başta “Uygulamayı indir” ve “Cihaz desteği ekle” ayrımını, mevcut mod matrisini ve bilinen sınırları göstermeli. `docs/quickstart-windows.md` kurulum, beklenen ekran ve sık hata çözümlerini içermeli.
- `scripts/doctor.ps1` değişiklik yapmadan kaynak bütünlüğü, üç kilit dosyası, Rust hedefi ve bileşenler, MSVC/SDK bulma, Node/npm, WebView2 ve geliştirme portunu kontrol etmeli. Türkçe sonuç kategorileri “hazır / eksik / isteğe bağlı” olmalı. Özel yol veya kimlik yazmamalı. Sürücü kurmamalı.
- Gelecekte temiz klonda kökten `cargo check --workspace --all-targets --locked`, `D/` içinde `npm ci` ve `npm run build`, ardından `npm run tauri dev` yönergeleri verilmeli. İlk bağımlılık edinimi ağ gerektirebilir. Geliştirme oturumu varsayılan olarak sahte veriyle başlamalı. Bu komutlar burada çalıştırılmadı.
- `docs/add-device.md` ve `docs/protocol-verification.md` seçimden temiz fixture’a, eşleşme testine, donanım kanıtına ve inceleme talebine kadar adımları göstermeli. `docs/privacy.md` paylaşım öncesi kontrol listesi içermeli.
- `scripts/new-device.ps1` önce profil şablonu üretmeli. Aynı dosyanın üzerine yazmamalı. `templates/profile/` örneği standart BLE pilini ve eksik hizmet testini içermeli. `templates/adapter/` yalnız yeni semantik gerektiğinde sahte taşıma, reddedilen komut ve bozuk yanıt testleriyle başlamalı. Bilinen aileye yeni model eklerken çekirdek değişmemeli.
- `AGENTS.md` kurallarını koruyup iki Rust hedefini, gizlilik taramasını, otomatik canlı test yasağını ve kanıt seviyelerini ekleyin. `docs/ai-prompts.tr.md` içindeki hazır yönergeler aynı adımların isteğe bağlı AI yardımıyla yürütülmesini sağlamalı. AI olmadan da form ve örnekler kullanılabilmeli.

**Kullanıma hazır iki istem**

> Yalnız paylaşıma uygun model özetini ve temiz test verisini incele. Bağlantı modunu, kanıtlanan standart özellikleri, eksikleri ve olası profil eşleşmelerini kaynaklarıyla listele. Donanıma erişme. Ham kayıt, seri numarası veya kullanıcı yolu isteme. Sonucu mevcut profil yeterli, yeni adaptör gerekli veya kanıt yetersiz olarak sınıflandır.

> AGENTS.md ve cihaz sözleşmesini izle. Verilen temiz örnekten yalnız profili ve çevrimdışı testleri hazırla. Aynı adlı başka model, eksik hizmet, erişim reddi ve yanlış revizyon için olumsuz test ekle. Üretici komutu, gerçek donanım erişimi ve yazma yetkisi ekleme. Çekirdek değişikliği gerekirse gerekçesini ayrı bildir. Gerçek deney yapılmadıysa donanım doğrulaması iddia etme.

## 10. Windows dağıtımı

**Mevcut durum.** `D/package.json:6–11` içindeki `build:desktop`, `tauri build --no-bundle` çağırıyor. `D/src-tauri/tauri.conf.json:2–10,28–36` paketlemeyi kapatmış. `D/src-tauri/Cargo.toml:11–16` üretimde frontend gömmeyi destekliyor. Bu ayarlar kurucu üretildiğini kanıtlamaz. Diskteki release EXE boyutu `research/devices/aula-f87/README.md:159–164` içindeki önceki kayıttan farklı. Eski açılış gözlemini mevcut dosyaya atfetmeyin.

**Birincil dağıtım önerisi.** Tek indirilebilir, imzalı NSIS `setup.exe`, [kullanıcı başına kurulum](https://v2.tauri.app/reference/config/) ve [çevrimdışı WebView2 yükleyicisi](https://v2.tauri.app/distribute/windows-installer/) kullanın. Paket daha büyüktür ancak ilk kurulum internet gerektirmez. Politika, eksik bileşen veya makine kapsamlı kurulum ek yetki gerektirebilir. Normal kullanımda yükseltme istemeyin. [WebView2 Evergreen](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution) varlığını kontrol edin. Çevrimdışı makineler için çalışma zamanı güvenlik güncellemelerinin nasıl ulaştırılacağını yayın notlarına ekleyin.

**İkincil seçenek.** WebView2 zaten mevcutsa gömülü frontend taşıyan imzalı EXE teknik olarak taşınabilir. Profil ve WebView verileri yine kullanıcı dizinine yazılabilir. Tek dosya, sıfır bağımlılık veya iz bırakmama garantisi vermeyin. MSI yalnız kurumsal talep halinde değerlendirilsin. `localhost:1420` üretimde gerekli olmamalı. İlk açılışta uygulama, çevrimdışı katalog ve tanı işlevleri dış bağlantı olmadan çalışmalı.

**Yayın güveni.** [Tauri imzalama](https://v2.tauri.app/distribute/sign/windows/) akışında iç EXE ve kurucuyu Authenticode ile imzalayın, zaman damgalayın, imzayı ve yayımlanan SHA-256 özetlerini denetleyin. Anahtar depo dışında tutulmalı. [Microsoft SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) dosya itibarını da değerlendirir. EV dahil imza uyarısız açılmayı garanti etmez. Güvenlik özelliklerini kapatma yönlendirmesi yapmayın. İmzalama maliyeti yayıncı kararıdır. Kullanıcıdan abonelik istenmez.

**Lisans ve kapsam.** `Cargo.toml:16–19` ve `D/src-tauri/Cargo.toml:1–5` MIT OR Apache-2.0 bildiriyor. Kök lisans metinleri ve otomatik yayın iş akışı bulunmadı. `D/package.json` özel npm paketi olarak işaretli. Açık kaynak yayımdan önce proje lisans metinlerini, arayüz/görsel haklarını ve iki Cargo kilidi ile npm kilidinden üretilen üçüncü taraf bildirimlerini doğrulayın. Varsayılan hedef Windows 11 x64. README’deki Windows 10 iddiasını yalnız ayrıca seçilmiş, desteklenen ve test edilmiş sürümler için sürdürün.

## 11. Bağımlılıklı uygulama yol haritası

**Öneri.** D = donanımsız, F = fiziksel cihaz, M = temiz Windows makinesi veya sanal makine. Ölçütler gelecek işler içindir.

| Faz ve önkoşul | İş | Ölçülebilir kabul koşulu |
|---|---|---|
| 1 · Başlangıç | Gizlilik ve kazanımları koruma | D. Yerel kaynak listesi eksiksiz, bağımlılık ve çıktı dizinleri aday değişiklikte yok. Temizlenmiş fixture ile iki Rust hedefi ve frontend doğrulanıyor. Geçmiş riski için sahip kararı var. F. Önceden doğrulanmış kablolu AULA kapsamı kayıt altına alındı. |
| 2 · 1 | Ortak uygulama katmanı ve güvenlik | D. CLI ve UI aynı adaydan aynı yetenek kararını alıyor. Yanlış nesil, yanlış mod, belirsiz hedef ve kuru çalışmada sıfır üretici aktarımı. F. AULA geçiş köprüsü seçilmemiş cihaza erişmiyor. |
| 3 · 2 | Bluetooth klavye keşfi ve seçim | D + F. En az bir Classic ve bir LE cihazda ayrı seçim, uyku, yeniden eşleme ve bağlantı kaybı sınandı. İki aynı model tek hedefe yanlış birleştirilmiyor. Radyo kapalı ve izin reddi ayrı görüntüleniyor. |
| 4 · 2, gerçek eşleştirme için 3 | İmza kataloğu ve eşleşme | D. Her imzanın pozitif örneği, aynı isimli yanlış cihazı ve yanlış mod örneği var. Tüm çakışmalar belirsiz. F. Destek iddiası yapılan her bağlantı gerçek örnekle eşleşiyor. |
| 5 · 3 + 4 | Güvenli otomatik analiz | D + F. İzinli standart pil okuması, geçersiz değer, eski önbellek ve erişim reddi ayrılıyor. Bilinmeyen cihazlarda üretici isteği ve CCCD yazması yok. Temiz tanı dışa aktarımı denetimden geçiyor. |
| 6 · 2 + 5 | Yetenek odaklı klavye arayüzü | D. Genel, kısıtlı, çevrimdışı ve doğrulanmış örneklerde desteklenmeyen işlem çağrılamıyor. F. Yazı girişi kesilmeden gerçek cihazda seçim ve bilgi gösterimi tamamlanıyor. |
| 7 · 2 + 4, son doğrulama için 6 | Yerel kayıt ve geçiş | D + M + F. Yeniden başlatma seçimi koruyor, yetkiyi korumuyor. Bozuk veri ve iki aynı model yanlış geri yüklemeye yol açmıyor. Eski AULA dosyaları korunuyor. |
| 8 · 1–7 | Windows paketi | M + F. Temiz standart hesapta ağ kapalıyken WebView2 mevcut ve eksik senaryoları, yükseltme ve kaldırma sınandı. İmza, lisans ve gizlilik denetimleri geçti. |
| 9 · 2 + 4, son prova için 8 | Başlangıç rehberi ve AI destekli entegrasyon | D + M. Yeni geliştirici temiz klonda rehberle örnek profili oluşturup test edebiliyor. Çekirdek değişikliği ve ücretli hizmet sayısı sıfır. |
| 10 · 6 + 7 + 9 | Fare ve kulaklık | D + F. ULTIMA mod matrisi ve bir fare örneği aynı sözleşmeden görünüm alıyor. Klavyeye özel alanlar zorunlu değil. Yeni donanım özelliği yalnız kendi kanıtıyla açılıyor. |

**Bağımsız yürütülebilen işler.** İlk aşamada yayın taraması, mevcut davranışın testlerle kaydı ve Windows API fizibilite deneyi ayrılabilir. Faz 2 sözleşmesi sabitlenince sahte keşif, katalog, arayüz taslakları, yerel veri geçişi ve dokümantasyon paralel ilerleyebilir. NSIS denemesi de erken başlayabilir. Donanım kanıtı gerektiren özellikler açık kalem olarak tutulur. Erken bir kurucu denemesi yayın onayı sayılmaz.

## 12. Kabul testleri ve yayın kapıları

**Mevcut temel.** `C/system-diagnostics/tests/pipeline_integration.rs:19`, `C/system-protocol/src/usbpcap.rs:686–837`, `C/system-cli/src/cli.rs:510–661` ve `C/system-device-aula/tests/aula_pipeline.rs:217–248,583–805,1848–2017` tanımlayıcı, sahte aktarım, yazma/geri okuma, değişim ve yeniden deneme örnekleri sunuyor. Aynı AULA dosyasında `1008–1009,1240–1241,1332–1333,1409–1410` canlı testler atlanmış durumda. Bazı “okuma” testleri de Feature gönderir. Toplu canlı testleri otomatik çalıştırmayın. `D/package.json:6–12` bir frontend test komutu içermiyor.

**Önerilen doğrulama planı**

- **CI ve sözleşme.** `AGENTS.md` bölüm 7’deki format, check, uyarısız Clippy, test ve build kapılarını hem kökte hem ayrı Tauri manifesti için uygulayın. Kilit dosyalarını koruyun. Frontend derlemesi, Rust–TS DTO uyumu, eski olay reddi ve ana pencere dışı IPC reddi test edilsin. Varsayılan testler cihaz açmamalı.
- **Kötü veri ve hata enjeksiyonu.** Kesik/aşırı büyük descriptor, yanlış rapor ID’si, sıfır dolgu, eski cevap, aynı UUID’nin birden çok örneği, beklenmeyen uygulama sürümü, sahte kanıt etiketi, yol geçişi ve aşırı profil boyutunda güvenli hata. Pil için 0 ve 100 kabul, 101 ve boş yanıt ret. Taklit taşıma çağrı günlüğü hem okuma isteğini hem değişiklik göndermeyi saymalı.
- **Yaşam döngüsü.** Hedef başına en az 10 kopma/bağlanma döngüsü, bir uyku/uyanma, bir yeniden eşleme ve işlem ortasında ayrılma. Yanlış hedefe aktarım, eski olayla yetki kazanma ve süresiz UI donması sıfır olmalı. Sistem API’si geç dönerse UI belirlenen süre sonunda bekleme/iptal durumu sunmalı.
- **Kablolu geriye uyumluluk.** F87 Pro’da kimlik, düzen, durum okuma, renk ve yan ışık, Fn koruması, makro, uyku, debounce, ses/CPU akışı ve yedek kapsamını ayrı satırlarda kaydedin. Kalıcı test yalnız izinli test cihazında, önceden incelenmiş işlemle ve kullanıcı onayıyla yapılır. Değişmeyen durumda yazma sayısı sıfır, geri okuma beklenen alanlarla aynı, korunmuş alanlar değişmemiş olmalı. Bluetooth’a bu sonuçlar aktarılmaz.
- **Veri geçişi.** Eski `%APPDATA%/SystemCore/aula` deposunu kullanıcı onayıyla salt okuyup yeni alana sürümlü kopyalayın. Şema, boyut, çakışma ve içerik kontrolü sonrası geçiş işaretini kaydedin. İşlem kesilirse yeniden çalıştırılabilir olsun. Orijinalleri silmeyin. Eski yedeklerin hedefi kesinleşmeden geri yüklemeyi açmayın.
- **Gizlilik ve paket.** Sentetik MAC, seri, kullanıcı yolu, kişisel ad, tuş/makro ve sahte sır işaretlerini tanı, hata ve IPC testlerine enjekte edin. Paylaşım çıktısında sıfır eşleşme isteyin. İmzalı son kurucuyu ve içeriğini de tarayın. Temiz hesapta Rust/Node/Vite yokken uygulama yürümeli. Uygulama dış ağa bağımlı olmamalı.

**Yayın kararı.** Açık yüksek etkili gizlilik sorunu, doğrulanmamış aktarım, yanlış hedef, kaybolan yedek veya başarısız kablolu regresyon varsa genel yayın durur. Destek tablosunda her etkin işlem için model, mod, revizyon, Windows sürümü, sonuç, tarih ve inceleyen kaydı bulunmalı. Test edilmemiş özel özellik kapalı kalır. Yalnız keşif ve standart bilgi sunan sürüm bu kapsam açıkça yazılırsa yayımlanabilir. Bu rapor bir test başarı belgesi değildir.

## 13. Riskler, sınırlamalar ve belirsizlikler

| Belirsizlik | Kanıtlanana kadar davranış | Kararı değiştirecek gözlem |
|---|---|---|
| AULA Bluetooth veya alıcının ayrı yönetim kanalı var mı? | Genel profil ve standart bilgiler. | İlgili modda ayırt edilebilir uç, güvenli sorgu belgesi ve aynı revizyonda gerçek deney. |
| Windows özel hizmeti sunuyor mu? | Erişim reddi veya erişilememe ayrı durum. Yöneticiye otomatik geçiş yok. | Paketsiz kullanıcı sürecinde farklı radyo/sürücülerle tekrarlanabilir erişim. |
| Yeniden eşleme veya rastgele adres sonrası cihaz aynı mı? | Bağ zayıfsa yeniden seçim. | Tekil Windows ilişkisi ve yeni oturumda tutarlı model kanıtı. |
| Alternatif Pro revizyonları aynı sayfa anlamlarına mı sahip? | Kanıtlanmamış kapsam kilitli. | Her revizyonda bağımsız okuma, kontrollü değişim ve geri dönüş kaydı. |
| Bluetooth sürekli RGB hızını ve güç tüketimini kaldırıyor mu? | Akış kapalı. | Ölçülmüş gecikme, kararlılık, enerji ve yazı girişi etkisiyle belirlenen güvenli sınır. |
| Eski yayınlar veya özel dosyalar dışarıya kopyalandı mı? | Yerel kapsam dışında bilinmiyor. | Depo sahibinin yayın, dağıtım ve geçmiş erişim incelemesi. |

## 14. Son mimarın karara bağlaması gereken sorular

1. İlk sürümün başarı ölçütü Bluetooth keşfi, standart bilgi ve kalıcı seçim mi, yoksa belirli bir modelde üretici kontrolü de zorunlu mu? İkinci durumda referans cihaz ve bağlantı modu hangisi?
2. Ortak VID/PID kullanan kablolu ailenin hangi **sorgu öncesi** kanıtı kimlik isteğine izin verecek? Hangi revizyonlar yalnız aday kalacak?
3. Geçmişteki seri ve yerel kimliklerin dış erişim kapsamını kim değerlendirecek? Yayın öncesi kabul veya ayrı iyileştirme kararını kim verecek?
4. Windows 11 x64 ilk hedef olarak yeterli mi? Hangi Windows 10 sürümleri, radyo aileleri ve gerçek Classic/LE örnekleri destek matrisine girecek?
5. İlk sürümde yerel profiller yalnız görünüm ve standart okuma ile mi sınırlı olacak? İleride katalog imzalama, anahtar değişimi, iptal ve sürüm düşürme korumasının sahibi kim olacak?
6. Eski AULA yedeklerinin hedefi kesinleşemediğinde yalnız görüntüleme kabul ediliyor mu? Yerel saklama süresi ve kullanıcı tarafından silme davranışı ne olmalı?
7. Genel ürün adına geçerken mevcut Tauri uygulama kimliği korunacak mı? Kurucu yükseltmesi, yan yana eski sürüm, yayıncı sertifikası ve lisans bildirimlerinin sorumlusu kim?

**Önerilen başlangıç kararı.** Önce yayımlanabilir ve geri dönülebilir bir temel oluşturun. İlk Bluetooth sürümünü güvenli seçim, açıklanabilir yetenekler ve yerel hatırlama ile sınayın. Her yeni üretici işlemini kendi modunda kazanılmış kanıtla açın.
