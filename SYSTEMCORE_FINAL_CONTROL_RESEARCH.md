# SystemCore — Evrensel çevre birimi denetimi için nihai teknik karar

**13 Aralık 2026 · Windows 11 x64 · Uygulama planı ve kanıt sınırları**

**Karar.** Mevcut `SystemCoreApp`, `DeviceRegistry`, `DeviceAdapter` ve `CommandPolicyGate` üzerinden seçilen uçta, belirli bir işlemi gerçekten uygulayabilen derlenmiş sağlayıcıları çalıştırın. İlk teslimde kablolu AULA’yı koruyun, Windows ses uçlarını ve ön planda HID LampArray aydınlatmasını ekleyin. Aynı teslimde AULA kablosuz ailesi için çevrimdışı çözücü ve karşılaştırma testleri hazırlayın. Yeni üretici yazmalarını fiziksel kanıta bağlayın. Sonraki iki gömülü aile VIA ve Logitech HID++ 2.0 olsun.

**Kanıt anahtarı.** *Kod* yerel çalışma ağacında görülen davranış, *kayıt* önceki proje deneyleri, *kullanıcı gözlemi* son Bluetooth deneyi, *dış kanıt* bağlantılı belge veya kaynak kodudur. Plan, öncelik ve kabul eşikleri **öneridir**. *Fiziksel* işaretli sonuçlar cihaz olmadan doğrulanamaz. Bir başka ürünün destek tablosu SystemCore testi sayılmaz.

## 1. Güncel uygulamanın denetim açığı

`HEAD ff54295` ve yerel değişiklikler birlikte değerlendirildi. `SYSTEMCORE_ARCHITECTURE_RESEARCH.md` özellikle 3, 5–8 ve 12. bölümleriyle önceki kararı açıklıyor. `docs/architecture-baseline-v1.md:9–42` sonraki tasarımı, `IMPLEMENTATION_STATE.md:5–45` daha yeni derleme ve test beyanını veriyor. İkincisinde 108 Rust testi geçmiş, beş canlı test atlanmış ve üç arayüz testi geçmiş görünüyor. Bu incelemede yeniden çalıştırılmadı. Son BLE gözlemi, kontrol noktasındaki açık fiziksel testlerin yalnız birini kısmen karşılıyor. `AGENTS.md:5–16,33–72` katman ve donanım güvenliği kuralları geçerli.

Dosya kısaltmaları aşağıdaki gibidir. `C/` = `crates/`, `S/` = `crates/system-app/src/`, `V/` = `crates/system-devices/src/`, `W/` = `crates/system-platform-windows/src/`, `A/` = `crates/system-device-aula/src/`, `D/` = `apps/aula-desktop/`. Satır numaraları yerel sürüme aittir.

| Kod kanıtı | Gerçekte çalışan yol | Denetime engel olan fark |
|---|---|---|
| `S/service.rs:313–357,410–486,664–698`, `W/bluetooth.rs:681–847,878–979,1072–1100`, `C/system-transport/src/gatt.rs:10–100` | WinRT kimliği veya adresle Classic/LE çözümleme, standart GATT keşfi, izinli BAS/DIS okuma, tekrar bulma. | `GattReadOnlyTransport` özel yazma ve abonelik yürütmüyor. Classic tanıması bir RFCOMM protokolü kurmuyor. Özellik bayrağı gerçek yazma yetkisi sağlamıyor. |
| `W/hid.rs:139–252,262–380,392–456,567–639`, `C/system-transport/src/windows_hid.rs:81–165`, `C/system-transport/src/windows_winusb.rs:14–76` | HID Input, Output, Get/Set Feature ve WinUSB kontrol/boru aktarımları gerçek I/O. | HID Output için bekleme sabit 2 saniye. Feature çağrıları eşzamanlı. Erişilebilir ayrı bir koleksiyon ve geçerli protokol gerekir. WinUSB mevcut uygun sürücüye bağlıdır, son kullanıcıdan sürücü değişimi istenmez. |
| `C/system-core/src/adapter.rs:38–54,98–138`, `S/service.rs:917–987`, `V/profile_schema.rs:20–54`, `V/matcher.rs:78–112,238–308` | Model, mod, kullanım, boyut ve hizmet imzaları, deterministik katalog. | `build_fingerprint` rapor kimliklerini boş, descriptor özetini `None` bırakıyor. Karakteristikler hizmetlerinden ayrıştırılıp düz listeye çevriliyor. V1 Input/Output boyutu, rapor yönü/ID ve kesin revizyon koşulunu ifade edemiyor. Aynı adaptörün eşit puanlı profilleri de çakışabilir. |
| `V/registry.rs:32–63`, `V/matcher.rs:7–12,35–42`, `V/analyzer.rs:39–119,159–306`, `templates/adapter/minimal_keyboard_adapter.rs:17` | Dört gömülü profil, standart gözlem değerlendirmesi, güvenli taslak. | `DeviceAdapter::plan_action` yalnız eylem türü alıyor. Parametreli yürütme ve yanıt sözleşmesi eksik. İncelenen üretim kodunda bu trait’i uygulayan genel yürütücü bulunmadı. Şablon örneği kendiliğinden kaydolmuyor. |
| `S/service.rs:567–586,751–796,990–1042`, `S/aula_bridge.rs:43–126` | Özel komut yolu `aula.wired_520` ve `execute_aula_command`. | Köprü kimliği kontrol edip kendi `refresh` taramasını açıyor. Seçilen koleksiyonun bağını doğrudan almıyor. Genel eşleme Fn ile ana katmanı birleştiriyor ve desteklenen yeteneklere üç işlem sınıfını birlikte veriyor. İç AULA kontrolleri daha dar, genel görünüm gelecekteki yetki kaynağı olamaz. |
| `W/audio.rs:39–95,156–180,246–270,380–403`, `A/reactive.rs:8–98` | Ses uçlarını listeleme, varsayılan çıkıştan WASAPI seviye analizi ve LED kareleri. | Uç ses seviyesi, mikrofon, kulaklık DSP/EQ veya fare DPI komut yürütücüsü bulunmadı. |
| `D/src/utils/capabilityGate.ts:32–70`, `D/src/App.tsx:485–535` | Yetenek kararıyla bölüm gösterme, genel inceleme ve AULA panelleri. | Aydınlatma, tuş ve makro panelleri AULA durum nesnesine bağlı. Yalnız yetenek eklemek başka cihazı denetlenebilir yapmıyor. |

### Önce giderilecek dört tutarsızlık

1. **Onay ve hedef.** `D/src/api/client.ts:36–42` nesil göndermiyor. `D/src-tauri/src/lib.rs:298–333` ve `S/service.rs:771–773` boş nesli kabul ediyor. `S/aula_bridge.rs:108–122` sıfır revizyon ve komut adıyla onayı aynı çağrıda hazırlıyor. `S/policy.rs:103–144,212–231` bekleyen belirtecin yokluğunu reddetmiyor, plan özetini ve beklenen revizyonu karşılaştırmıyor. Bu, isteğin kullanıcıya gösterilen değişiklikle aynı olduğunu kanıtlamaya yetmez.
2. **Sorgu ve iptal.** `S/policy.rs:180–191` aktif sorguya eşleşme düzeyinde izin veriyor. `S/service.rs:568–585` köprü etkinleştirmesini, `D/src-tauri/src/lib.rs:267–282` doğrudan yenilemeyi çağırıyor. `A/session.rs:893–923,1281–1336` içindeki kimlik okuması gönderim gerektirir. `S/service.rs:173–178,756–789` ortak kilidi I/O süresince tutabiliyor. `W/bluetooth.rs:303–333` beklemeyi sonlandırıyor, alttaki WinRT işinin bittiğini kanıtlamıyor.
3. **Katalog tutarlılığı.** `S/service.rs:121–126,818–845` başlangıçta profilleri yüklüyor. Kaydetme diske yazdıktan sonra kayıt yapıyor. Silmede bellekteki katalog kaldırımı görünmüyor. Değişiklikten sonra doğrulanmış yeni katalog görüntüsüne atomik geçiş ve etkilenen planların iptali gerekli.
4. **Paylaşım sınırı.** `S/diagnostics.rs:96–122` sınırlı bir veri nesnesi kullanıyor ancak üretici, model, sürüm, UUID ve eksik kanıt metinlerini doğrudan kopyalıyor. Standart UUID güvencesi son noktada uygulanmalı. Ürün adı kullanıcı tarafından değiştirilebilir. Yeni kanıt alanları paylaşılmadan önce değer düzeyinde de sınanmalı.

## 2. Ulaşılabilir en geniş denetim kapsamı

**Varsayım.** Kullanıcı tek EXE ile çevrimdışı çalışır. Windows sürücüleri ve ilgili işletim sistemi bileşenleri kuruludur. İlk teslimde bir etkin fiziksel hedef seçilir. O hedefin ses, HID ve aydınlatma uçları ayrı karar alır.

**Kapsam ölçüsü.** Başarı birimi *aile × model/revizyon × bağlantı modu × eylem × etki* satırıdır. Örneğin “alıcı üzerinden DPI okundu” ile “alıcı üzerinden kalıcı DPI yazılıp geri okundu” iki ayrı sonuçtur. Yayın tablosunda gözlenen, eşleşen, sınanmış okuma, sınanmış geçici yazma ve sınanmış kalıcı yazma sayıları ayrı tutulur. Cihaz havuzu belli olmadan kapsama yüzdesi vermeyin.

### Referanslara uygulanması

- **Kayıt ve kod — kablolu AULA.** `research/devices/aula-f87/README.md:82–133`, `A/protocol/wired_520.rs:29–55,416–461`, `A/session.rs:983–1010,1501–1633,1694–1730,2524–2601` kimlik, aydınlatma, palet, yan ve tuş başı renk, ana/Fn katman, makro, debounce, uyku, yedek/geri okuma ve geçici ses/CPU akışını destekliyor. `A/command.rs:20–32,81–126` içindeki pil, firmware ve raporlama hızı adları tek başına uygulama kanıtı sağlamıyor. `A/capability.rs:854–865` hız okuma ve yazmayı ayırıyor. Bildirilen USB aralığı nominaldir.
- **Kullanıcı gözlemi — F87 Pro LE.** `3554:FA07`, başarılı WinRT çözümleme, dört standart hizmet, görünür özel hizmet yok, standart pil başarılı, HOGP erişimi kısıtlı. Üretici HID koleksiyonu `FF02:0002`, rapor `0x13`, Input ve Output 20’şer bayt, Feature yok. Bu gözlem mevcut `build_fingerprint` alanlarından bütünüyle üretilemiyor. Ana inceleme yolu ayrı HID Output/Input olmalı. USB `258A:010C` ve 520 baytlık Feature yolu uygulanmaz.
- **Dış kanıt — güçlü aile adayı.** [Lumen75 Windows uç seçimi](https://github.com/whiskey00/lumen75/blob/main/src-tauri/src/win.rs) F75 için aynı LE ürün kimliği ve kullanım çiftini, [Rust çerçevesi](https://github.com/whiskey00/lumen75/blob/main/src-tauri/src/protocol.rs) aynı rapor kimliği ve toplam uzunluğu tanımlıyor. [F75 Hub protokol notu](https://github.com/bakiakyol/aula-f75-hub/blob/main/docs/protocol.md) alıcı ve Bluetooth’ta parçalanmayı ve paket kaybını belgeliyor. Lumen75 bu çalışmadan uyarlanmış, iki bağımsız doğrulama sayılmamalı. [Deney notu](https://github.com/whiskey00/lumen75/blob/main/CLAUDE.md) Bluetooth okuması ile henüz denenmemiş yazmaları ayırıyor. [F87 Pro Linux çalışması](https://github.com/leetrat/aula-f87-rgb) `3554:FA09` alıcısında kalıcı RGB bildiriyor. Bu farklı moddur. **Karar.** Kablosuz çerçeve ayrıştırıcısı için yeterli dayanak var. F87 Pro LE’ye gönderilecek güvenli ilk sorgu veya yazma için doğrudan kanıt bulunmadı. F75 tuş konumları ve sayfa sınırları taşınmayacak.
- **Kod — Gamepower ULTIMA.** `profiles/builtin/gamepower_ultima_modes.json:1–26` yalnız alıcı için `readonly.metadata` tanımlar. `V/gamepower_ultima.rs:60–135` alıcı pili belirsiz, kablolu pil desteksiz, Bluetooth pili ölçüme bağlı ayrımını yapar. `research/devices/gamepower-ultima/README.md:61–89,132–148` önceki araştırmayı kaydeder. İlk gerçek denetim Windows ses ve mikrofon ucu olabilir. Cihaz EQ’su veya alıcı pilini açmayın. Başka ürünle aynı kullanım sayfası protokol kanıtı değildir.

## 3. Yetenek ve taşıma fizibilite matrisi

**S** erişilebilen ve doğrulanabilen standart yol. **W** Windows uç veya yazılım denetimi. **A** bilinen aile, **M** ayrıca model/revizyon kanıtı, **K** sistem erişimi kısıtlı, **—** bu arayüz tek başına yeterli değil. Her hücre olasılığı gösterir. Ürün desteği için 12. bölümdeki testler gerekir. Alıcı sütunu, bilgisayara USB olarak bağlanan radyo köprüsüdür. Son sütun HOGP’den ayrı özel GATT hizmetidir.

| İşlem | USB HID / üretici USB | 2,4 GHz alıcı | Classic HID / ayrı hizmet | BLE HID / HOGP | BLE özel GATT |
|---|---|---|---|---|---|
| Standart pil yüzdesi ve ayrı şarj bilgisi | S veya A | A/M | W veya A | S, erişim koşullu | A |
| Genel RGB ve parlaklık | S veya A | S veya A | S veya A | S veya A/K | A |
| Tuş başı renk, bölge, yön ve efekt | S/M veya A | S/M veya A | S/M veya A | S/M veya A/K | A/M |
| Sesle eşzamanlı canlı renk | W + S/A | W + S/A | W + S/A | W + S/A/K | W + A |
| Tuş ve fare düğmesi atama, Fn katmanı | A/M | A/M | A/M | A/M/K | A/M |
| Cihaz makrosu ve kayıt yuvaları | A/M | A/M | A/M | A/M/K | A/M |
| Fare DPI, ayrı eksen, aşama | A/M | A/M | A/M | A/M/K | A/M |
| Donanım raporlama hızı | A/M | A/M | M/K | M/K | M |
| Debounce, uyku, boşta kapanma | A/M | A/M | A/M | A/M/K | A/M |
| Ses seviyesi, çıkış ve mikrofon sessize alma | W¹ | W¹ | W¹ | W¹ | — |
| Kulaklık sidetone, EQ, DSP, sohbet dengesi | A/M | A/M | A/M | A/M/K | A/M |
| Yerleşik profil, kalıcı bellek ve geri yükleme | A/M | A/M | A/M | A/M/K | A/M |
| Kimlik ve yayımlanmış sürüm bilgisi | S/M | M | W/M | S/M | A/M |

¹ Windows ses uç noktası ayrıca mevcut olmalı. Classic ses veya LE Audio, klavye tipi HID/HOGP üzerinden taşınmaz. [Windows LE Audio](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/bluetooth-low-energy-audio) uygun yığında ses ve mikrofon profillerini yönetir. [Core Audio](https://learn.microsoft.com/en-us/windows/win32/coreaudio/endpointvolume-api) donanım desteği yoksa yazılımsal kontrol sağlayabilir. Windows işaretçi hızı optik DPI ölçümü değildir. Medya tuşu raporu, cihaz belleğine tuş eşleme komutu değildir.

**Sınırlar.** Sınıf standardına uygun bir LampArray gerçekten Windows’a sunulmuşsa taşıma türünden bağımsız olarak Windows API’sini sınayın. Ana klavye TLC’sine erişim veya her kablosuz modda LampArray beklenmez. Efekt üreten uygulama kapanınca animasyonun sürmesi ayrı bir cihaz belleği yeteneğidir. Bluetooth bağlantı aralığı USB polling değeriyle aynı değildir.

## 4. Protokol ekosistemi ve gerçek entegrasyon maliyeti

Tabloda “gömülü”, Windows bileşenleri dışında ek çalışma zamanı süreci gerektirmeyen çevrimdışı SystemCore yolunu ifade eder. Örnek kapsamlar kaynakların gösterdiği ailelerdir. Farklı model, taşıma ve firmware için destek devralınmaz.

| Birincil kaynak ve gözlenen kapsam | Platform, çalışma zamanı ve lisans | Rust kararı ve maliyet |
|---|---|---|
| [Windows Dynamic Lighting](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/lighting-dynamic-lamparray), [LampArray API](https://learn.microsoft.com/en-us/uwp/api/windows.devices.lights.lamparray). Klavye, fare, ışık şeridi ve sunulan diğer diziler. Renk, parlaklık, tekil lamba ve uygun eşlemede tuş. | [Yerel firmware veya VHF](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/dynamic-lighting-devices) ile sunulabilir. Windows API, WinRT bağları. Ön plan Win32 destekli. Ortam aydınlatması için paket kimliği ve bildirim gerekir. | Düşük–orta. `windows` ile gömülü ön plan kontrolü. Üretici sürücüsüne muhtaç VHF örneklerini paketsiz kapsam olarak vaat etmeyin. |
| [USB HID Usage Tables](https://www.usb.org/sites/default/files/hut1_5.pdf), [Windows HID](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/keyboard-and-mouse-hid-client-drivers). Klavye, fare, tüketici kontrolleri ve ayrı üretici koleksiyonları. | Yerleşik HIDClass. [HIDAPI](https://github.com/libusb/hidapi/blob/master/LICENSE.txt) C tarafı seçenekli lisanslı, mevcut Rust sarmalayıcı MIT. Standart metinlerin dağıtım hakları ayrıdır. | Mevcut HID yolunu kullanın. Sınıf standardı RGB, DPI, makro veya bellek komutlarını genel olarak tanımlamıyor. Özel koleksiyonun maliyeti aileye bağlı. |
| [Bluetooth SIG BAS 1.1](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/BAS_v1.1/out/en/index-en.html), [atanmış numaralar](https://www.bluetooth.com/specifications/assigned-numbers/), [Windows GATT](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/gatt-client). BLE pil, durum ve cihaz bilgisi. | WinRT gömülü, standartların kendi koşulları var. HOGP’nin çalışması özel GATT erişimini garanti etmez. | Düşük. Mevcut salt okuma yolunda isteğe bağlı Battery Level Status alanlarını sınayın. Yüzdeden şarj durumu üretmeyin. |
| [Windows EndpointVolume](https://learn.microsoft.com/en-us/windows/win32/api/endpointvolume/nn-endpointvolume-iaudioendpointvolume). Render/capture ucu olan kulaklık, hoparlör ve mikrofon. | Windows COM, USB, alıcı, Classic veya LE ses ucu. Windows API şartları geçerli. | Düşük. Gömülü, geniş kapsam. Ses düzeyi ve mute. Üretici DSP’si için ayrı yol. |
| [OpenRGB](https://openrgb.org/), [aygıt matrisi](https://openrgb.org/devices_pipeline.html), [SDK protokolü](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Documentation/OpenRGBSDK.md?ref_type=heads). Klavye, fare, kulaklık ve kasa RGB’sinde denetleyici, bölge ve LED güncellemeleri. | Windows dahil. Sunucu GPLv2. Aygıt ve mod desteği denetleyiciye özgü. [Ağ SDK’sı](https://openrgb.org/sdk.html) için çalışan OpenRGB gerekir. | Orta. İsteğe bağlı yerel istemci çevrimdışı çalışabilir. Yalnız istemci gömülebilir. Ana EXE kapsamına katmayın. |
| [QMK Raw HID](https://docs.qmk.fm/features/rawhid), [VIA firmware](https://github.com/qmk/qmk_firmware/blob/master/quantum/via.c), [VIA istemcisi](https://github.com/the-via/app/blob/main/src/utils/keyboard-api.ts), [tanım biçimi](https://www.caniusevia.com/docs/specification/). Dinamik tuş haritası, katman, sunulursa makro ve aydınlatma. | Etkin firmware ve erişilebilir Raw HID gerekli. Önce USB. QMK ilgili dosya GPLv2 veya sonrası, [VIA uygulaması GPLv3](https://github.com/the-via/app/blob/main/package.json). JSON hakları ayrı. | Orta. Bağımsız Rust istemcisi gömülü çalışabilir. QMK etiketi VIA anlamına gelmez. Düzen verisi ve protokol sürümü zorunlu. |
| [Vial firmware](https://github.com/vial-kb/vial-qmk/blob/vial/quantum/vial.c), [istemci](https://github.com/vial-kb/vial-gui/blob/main/src/main/python/protocol/keyboard_comm.py), [GUI](https://github.com/vial-kb/vial-gui). Kimlik, cihazdaki tanım, tuş eşleme ve desteklenirse VialRGB. | Windows GUI mevcut. İlgili firmware GPLv2+, GUI GPLv2. USB HID öncelikli. Fiziksel kilit açma süreci var. | Orta–yüksek. VIA ile taşıma altyapısını paylaşın. Ayrı sürüm, tanım ve kilit sözleşmesi. Bağımsız gömülü istemci, Python gerektirmez. |
| [ZMK Studio](https://zmk.dev/docs/features/studio), [mesajlar](https://github.com/zmkfirmware/zmk-studio-messages), [taşıma seçimi](https://github.com/zmkfirmware/zmk/blob/main/app/src/studio/CMakeLists.txt), [GATT uygulaması](https://github.com/zmkfirmware/zmk/blob/main/app/src/studio/gatt_rpc_transport.c). Uyumlu klavyede mevcut davranışların ve katmanların düzenlenmesi. | Windows yerel istemcisi var. USB seri ve uygun yerel BLE istemcisi. Studio etkinliği, fiziksel açma, RPC ve BLE bildirim/indication kurulumu gerekir. Mesajlar ve ilgili firmware MIT, [Studio uygulaması](https://github.com/zmkfirmware/zmk-studio) Apache-2.0. | Yüksek. Lisanslı protobuf tanımlarıyla gömülü istemci mümkün. Mevcut salt okunur GATT yetersiz. Yeni davranış veya her makroyu oluşturabilme varsayılmamalı. |
| [libratbag ve ratbagd](https://github.com/libratbag/libratbag), [HID++ sürücüsü](https://github.com/libratbag/libratbag/blob/master/src/driver-hidpp20.c), [G502 HERO kaydı](https://github.com/libratbag/libratbag/blob/master/data/devices/logitech-g502-hero.device). Fare DPI, oran, düğme, bellek ve özellik sorguları. | MIT proje, ilgili dosya koşulları doğrulanmalı. [Linux udev bağımlılığı](https://github.com/libratbag/libratbag/blob/master/meson.build), ratbagd D-Bus hizmeti. G502 kaydı USB ve özel indeks davranışı içeriyor. | Orta–yüksek. Windows’a daemon taşımayın. İncelenmiş saf protokol ve model kurallarını Rust’a uyarlayın. Gömülü, çevrimdışı. |
| [Logitech HID++ 2.0](https://github.com/libratbag/libratbag/blob/master/src/hidpp20.h), [Solaar kapsamı](https://github.com/pwr-Solaar/Solaar), [özellik kodu](https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/hidpp20.py). Logitech fare, klavye ve alıcıları. Pil, seçili DPI, işlev ve profil türleri. | USB, desteklenen alıcı yuvası veya Bluetooth alt kümeleri. Solaar Linux/Python, ilgili dosya GPLv2+. Protokol belgeleri ve uygulama lisansı ayrı. | Orta. MIT kaynağını temel alın. Windows HID üstünde sürüm ve özellik indeksini model bazında doğrulayın. HID++ 1.0, 2.0 ve diğer Logitech protokollerini ayırın. |
| [OpenRazer](https://github.com/openrazer/openrazer), [fare sürücüsü](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.c), [ortak raporlar](https://github.com/openrazer/openrazer/blob/master/driver/razerchromacommon.c). Seçili klavye, fare ve diğer RGB ailelerinde DPI, efekt ve güç işlemleri. | Linux çekirdek sürücüleri, D-Bus ve Python. İncelenen sürücü GPLv2+. USB veya belirli alıcı desteği Bluetooth kanıtı sağlamaz. | Yüksek. Windows servisi olarak alınmayacak. Yalnız bağımsız doğrulanmış kullanıcı modu yolu varsa sonraki gömülü aile adayı. |
| [HeadsetControl](https://github.com/Sapd/HeadsetControl), [Arctis 7](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/steelseries_arctis_7.hpp), [SteelSeries ortak protokolü](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/protocols/steelseries_protocol.hpp). Pil, sidetone, destekli modellerde EQ/LED/uyku. | Windows desteği olan C++ ve HIDAPI, GPLv3. USB veya alıcı uçları. Bluetooth ayarı bulunması bilgisayarın Bluetooth üzerinden denetimini kanıtlamaz. | Orta–yüksek. DLL/FFI ile doğrudan bağlamayın. Seçili ailede bağımsız gömülü uygulama veya ayrı isteğe bağlı araç. İlk sürümde Core Audio yeterli. |

## 5. Kapsam ve emek sıralaması

Öncelik, doğrulanabilir yeni eylem sayısı, Windows erişimi, mevcut kod ve dış bağımlılığa göre niteliksel olarak verildi. Gerçek kurulu cihaz istatistiği yok.

1. **Core Audio ve LampArray birlikte.** İki yerel API, markalar arasında görünür sonuç. Core Audio daha geniş erişim, LampArray doğrudan ışık etkisi sağlar. Standart pil durumunu aynı aşamada tamamlayın.
2. **AULA kablosuz çözümlemesi.** İmza ve fiziksel örnek hazır olduğundan ilk teslimde yalnız çevrimdışı iş. Kanıt beklerken diğer aileleri durdurmayın.
3. **VIA USB.** İlk yeni klavye yapılandırma ailesi. Tek bir bilinen kartta harita okuma, sonra geri alınabilir tek tuş ataması. Farklı düzenleri veriyle büyütün.
4. **HID++ 2.0.** Önce doğrudan USB farede özellik listesi ve DPI, sonra tek alıcı yuvası. Genişleme değeri yüksek, yönlendirme riski daha büyük.
5. **Vial, ardından ZMK Studio.** Birincisi USB altyapısını paylaşır. İkincisi açık mesaj şeması ve BLE değerine karşın yeni taşıma gerektirir.
6. **Kulaklık DSP ve diğer üreticiler.** Önce erişilebilir bir referans cihaz ve açıkça kullanılabilir kaynak bulunmalı. OpenRGB bağlantısı ayrı tercihtir. Yalnız harici yazılımla çalışan cihaz sayısı gömülü kapsam ölçüsüne girmez.

## 6. Yeniden kullanım ve lisans kararı

Kök `Cargo.toml` ve `D/src-tauri/Cargo.toml` içindeki MIT OR Apache-2.0 çizgisini koruyun. Bu, tüm dış bileşenlere aynı lisansı atama hakkı vermiyor.

- **Tercih edilen yol.** Windows API’leri, mevcut Rust taşıma kodu, lisansı uygun saf protokol parçaları ve yeniden dağıtım izni doğrulanmış veriler. [Lumen75 MIT](https://github.com/whiskey00/lumen75/blob/main/LICENSE) ve [F75 Hub MIT](https://github.com/bakiakyol/aula-f75-hub/blob/main/LICENSE) için türev parça alınırsa iki kaynağın atıf zincirini koruyun. MIT izni uyumluluk kanıtı sağlamaz.
- **Güçlü karşılıklılık içeren kaynaklar.** GPL uygulamaların kodunu, tablolarını veya çevirisini doğrudan mevcut ikiliye katmayın. Özgün şartnamesi, izinli davranış kayıtları ve bağımsız test vektörleriyle uygulayın. Belirsiz veri lisansında özgün model tanımı oluşturun. Ayrı süreç tek başına tüm dağıtım yükümlülüklerini çözmez.
- **Yayın kaydı.** Her dış öğe için URL, sabit commit/sürüm, dosya, kod/veri ayrımı, lisans, değişiklik ve bildirim metni kaydedilsin. Hareketli dal bağlantıları bu raporun araştırma adresleridir. Derlemeye alınacak malzeme ayrıca sabitlenmeli. Hak belirsizse dağıtım dışı bırakın. [MIT](https://opensource.org/license/mit), [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0), [GNU GPL koşulları](https://www.gnu.org/licenses/gpl-faq.html) esas alınarak birleşik dağıtım ayrıca incelensin.

## 7. Otomatik tanıma ve araştırma stratejisi

### EXE’nin tek başına yapacağı işler

1. **Ucu tanı.** `C/system-discovery/src/candidates.rs:52–101,124–159,324–364,652–716` üzerinden fiziksel aday ile arayüzü ayır. Kullanıcının seçtiği hedefin arka uç tanıtıcılarını oturumluk uç kimliğiyle bağla. Model, VID/PID kaynağı, taşıma, varsa alıcı alt aygıtı, revizyon ve kategori uyuşmazlıklarını kaydet. Ad yalnız sıralama ipucu olsun.
2. **Mevcut kanıtı zenginleştir.** `W/hid.rs:567–639` ve `C/system-transport/src/windows_hid.rs:81–116` üzerinden rapor türüne göre kimlikleri al. Koleksiyonun azami tampon uzunluğunu belirli bir raporun gerçek yük uzunluğundan ayır. Rapor ID öneki ve Windows dolgusunu iki kez sayma. Tanımlayıcı özeti yalnız aynı kaynak ve normalleştirme sürümüyle karşılaştırılabilir. Okunamaz alan “eksik” kalsın.
3. **GATT bağlamını koru.** Hizmet örneği → karakteristik → okuma/yazma/indication özellikleri ve erişim sonucu şeklinde sakla. Yalnız bilinen standart alanları oku. Özel UUID’nin varlığı, yazılabilir bayrağı ve bildirim desteği komutun ne yaptığını göstermez. [GATT aboneliği](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/gatt-client) CCCD değişikliği gerektirebilir.
4. **Adayı daralt.** Önce zorunlu dışlamalar, mod ve aynı uç üzerindeki imza koşulları. Sonra model, sürüm ve belgelenmiş varyant. Puanı yalnız açıklama ve sıralama için kullan. Eksik zorunlu delil, aynı marka başka donanım, iki eşdeğer aday veya uyuşmayan firmware varsa üretici yolunu kilitle. Standart ses ve ışık değerlendirmesi bağımsız devam etsin.
5. **Sorgu hakkını ayrı doğrula.** `Matched` görüldüğünde bile yalnız derlenmiş, kapsamı dar, ilk gönderimden önce güvenliği bağımsız olarak incelenmiş kimlik sorgusu çalışabilir. Ayar okuma dahi Output/Feature gönderebilir. Bilinmeyen cihaza komut, rapor kimliği taraması, abone olma veya yoklama yok. Geçerli yanıt ve gerekli oturum kanıtı gelirse yalnız ilgili işlem için `Verified` üret.
6. **Sonuç ver.** Örneğin “Pil okunuyor. Bu Bluetooth bağlantısında ışık komutu doğrulanmadı. Kablolu mod için destek var.” İkinci cümleyi ancak aynı modelin o modda kanıtı varsa göster. Yerel taslak ve güvenli tanı özeti üret.

### Ek araç veya fiziksel deney gerektiren işler

| Aşama | Uygulanacak yöntem | Kanıt sayılmayacak sonuç |
|---|---|---|
| Standart gözlem | `V/analyzer.rs:119–154` ile kullanıcı tarafından başlatılan önce/sonra pil ve hizmet karşılaştırması. | Hizmet listesi değişti diye RGB komutu belirlendiği varsayılmaz. |
| Üretici programı | Kullanma hakkı olan cihazda, ilgili bağlantıda üretici uygulamasının gerçekten ayar değiştirdiğini önce gözle. Tek ayarı A–B–A değiştir. Boşta trafik ve farklı değerle bağımsız karşılaştırma al. | USB ile yapılan değişim Bluetooth komutu göstermez. Program Bluetooth modunda ilgili ayarı sunmuyorsa o mod için kayıt araştırmasını durdur. |
| USB veya Bluetooth gözlemi | USB için isteğe bağlı USBPcap/Wireshark, Bluetooth için [Microsoft BTVS](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/testing-btp-tools-btvs) HCI izi. Ek araç, izin veya yönetici gerekebilir. İz alınırken kişisel giriş kullanılmasın. HCI kablosuz ortamın eksiksiz kopyası değildir. | EXE’nin başka uygulamanın bütün HID/GATT işlemlerini pasif gördüğü veya şifreli özel yükün çözüldüğü iddia edilmez. |
| Çevrimdışı analiz | `C/system-diagnostics/src/research.rs:257–335,585–686` ile USB içe aktarımı, `C/system-protocol/src/usbpcap.rs:133–140,254–270` ile klasik PCAP, `C/system-protocol/src/research.rs:206–310,449–485,602–647` ile fark, zaman korelasyonu, toplam/CRC adayları. HCI için önce ayıklanmış yön, zaman, kanal ve yük kayıtlarını aynı oturum modeline alan ayrı içe aktarıcı gerekir. | USBPcap ayrıştırıcısı HCI çözücüsü değildir. Tek eşleşen toplam formülü veya ACK semantik kanıtı değildir. |
| Kanıt yükseltme | Kaynak lisansı ve sürümü, deney kapsamı, gözlenen etkiler, kontrol verisi ve başarısız denemeleri kaydet. Yeni bir kaydı önceden tahmin edip bağımsız incelemeye sun. Gerçek işlem için ayrıca izinli donanım testi gerekir. | AI önerisi, taklit taşıma, salt katalog veya tek başarılı ışık değişimi başka işlem için izin sağlamaz. |

**F87 Pro LE için durma ölçütü.** Ayrıştırıcı yalnız yerel veya sentetik kayıt alır. F75 aday biçiminde 20 bayta rapor ID dahildir. Parça sayısı ve sırası, alt alan, en fazla 14 bayt yük ve son bayttaki sekiz bit toplam ayrı kontrol edilir. Eksik, karışık, yinelenen veya çelişkili parçalar başarısız sayılır. Eşleşen tek paket aileyi kanıtlamaz. F87 Pro LE’ye özgü izinli iz veya belge yoksa çıktı “biçim adayı” düzeyinde kalır. Başka cihazdan alınmış okuma isteği bile gönderilmez. Bir sonraki adım kullanıcıya seçenek sunmak ve diğer ailelere geçmektir.

## 8. Nihai mimari kararı

**Tek bileşim noktası.** Yeni bir evrensel servis, ikinci katalog, ayrı kural motoru veya dinamik eklenti sistemi kurmayın. `system-app` içindeki oturum ve politika bütün ürün eylemlerini yönetsin. `system-devices` içinde sınırlı bir derlenmiş adaptör dizini ve mevcut katalog birlikte kullanılsın. `system-device-aula` kendi köprüsüyle aynı yürütme sözleşmesine bağlansın. Bu paket bugün keşif katmanına bağlı olduğundan adaptörü doğrudan `system-devices` içine bağımlılık olarak eklemeyin. Bileşimi `SystemCoreApp::with_backends` yapsın.

```text
React / Tauri IPC ve ürün CLI
              ↓
SystemCoreApp → seçim, oturum, yerel kayıt, yetenek görünümü
    ├─ system-discovery → system-platform-windows
    ├─ DeviceRegistry / ProtocolCatalog → DeviceAdapter → saf kodek
    └─ CommandPolicyGate → hedefe bağlı işlem kuyruğu
                             ├─ Windows ses / LampArray bağlantıları
                             ├─ sınırlandırılmış HID / GATT aktarımı
                             └─ hedefe bağlı AulaBridge → AulaService
Araştırma CLI → system-diagnostics → system-protocol → incelenmiş kanıt
```

**Bağımlılık yönü.** `system-core` veri ve sözleşme tutar. Windows nesneleri `system-platform-windows` içinde açılır. `system-transport` dar işlem arayüzleri sağlar. `system-devices` plan ve yorumlama yapar, tanıtıcı açmaz. `system-protocol` platformdan bağımsızdır. Araştırma verisi çalışma zamanında otomatik güven kazanmaz.

### Asgari genişletme sözleşmesi

| Var olan dayanak | Tek seferlik genişleme | Sonraki aile ne sağlar? |
|---|---|---|
| `DeviceFingerprint` ve `HidReportSignature` | Uç başına yön/ID/uzunluk, kaynak, hizmet ilişkisi, bilinen revizyon, erişim, gerekiyorsa alıcı yuvası. Gerçek yol yalnız backend’de. | Zorunlu imza, dışlama, izinli varyant ve karşı örnek. |
| `ProtocolCatalog` | Her eylem için uygun sağlayıcıları ayır. Standart özellikler marka profiliyle birlikte bulunabilsin. Aynı eylem ve uçta tek sahip. | Gömülü profil, adaptör kimliği, model sınırları, düzen, doğrulanmış eylem ve kanıt bağlantısı. |
| `DeviceAdapter` ve `AdapterPlan` | Türlü parametre, hedef ve son gözlemi alan planlama. İç yürütme adımı, hata/yanıt doğrulayıcı ve yalnız özet dönen IPC. | Eylem parametreleri, etki sınıfı, kabul edilebilir yanıt, süre, hız ve kurtarma kuralı. Ham paket IPC’si yok. |
| `CapabilityDecision` ve `CommandPolicyGate` | Eylem, sağlayıcı, uç, neden, yetki, destek kaynağı, oturum ve yapılandırma revizyonu. Özellik başlığından izin çıkarma. | İzinli aralık, seçim listesi, okuma/önizleme/kaydetme ayrımı, gerçek doğrulama seviyesi. |
| `AppSnapshot` | Genel panel alanları ve bağlı uçlar. AULA’ya ait ek görünüm korunur. | Mevcut denetimler ile ifade edilebilen ayar yalnız veri gerektirir. Yeni görsel davranış gerekiyorsa kategori bileşeni. |

**Sahiplik.** Her eylem için önce kullanıcının seçtiği mod ve hedef, sonra kanıtlı uyum aranır. Geçici standart aydınlatmada varsayılan LampArray, AULA’nın özgül ayarlarında kendi adaptörü, Windows ses eyleminde yalnız Core Audio. Aynı ışık alanı için iki sürücü eşzamanlı çalışmaz. Erişim reddedilince sessizce başka yoldan yazmayı denemeyin. Ortak renk motoru cihazdan bağımsız konumlu kare üretir. Kodlayıcı fiziksel tuş veya bölge eşlemesini yapar. Ortak giriş düzenleyicisi ilk VIA tesliminde eklenir. İlk aşamada sanal klavye, global kanca, ses sürücüsü veya sistem çapında EQ eklenmez.

**Bağlantılar arası davranış.** Fiziksel aygıt, taşıma oturumu ve yönetim ucu ayrı nesnelerdir. Aynı kapsayıcı veya doğrulanmış Windows ilişkisi güçlü ipucudur. Birden fazla adresle eşleşme, aynı alıcıdaki farklı yuvalar veya belirsiz kardeş kaydı varsa ilkini otomatik seçmeyin. Kullanıcının “aynı cihazım” ilişkisi tercih paylaşabilir, yetki taşımaz. Uygulama yükü ve tüm alan anlamları aynıysa saf kodek paylaşılır. Rapor türü, paket boyu, parçalama, ACK, sıra ve zamanlama mod bazında tutulur. Farklı alan anlamı ayrı varyant gerektirir.

**Kalıcı ayarı başka modda kullanma.** Yalnız kaynak modun onaylı kaydetme eylemini kullanın. Geri okuyun, uygulama akışını durdurun, yeniden açma ve mod değişiminden sonra diğer modda gözleyin. Sonucu özellik başına “bu modda düzenlenebilir / diğer modda korunuyor / yalnız uygulama açıkken / bilinmiyor” biçiminde saklayın. Aynı ayar korunuyorsa bile ikinci modda yazma yetkisi doğmaz.

**Kullanıcı onayı.** Seçim ve standart sorgular ek protokol penceresi açmaz. Kullanıcının bilinçli ses kaydırıcısı veya ışık önizleme eylemi, uygun oturumda yalnız o denetime izin verir. Açık salt okuma kilidi varken yazma yapılamaz. İstenirse panelde bir defalık “Denetimi etkinleştir” kullanın. Her kare için onay istemeyin. Windows’un hatırlayabileceği uç ayarlarını açıkça etiketleyin. Cihaz belleğine yazmada değişiklik özeti ve tek “Cihaza kaydet” onayı zorunludur. Fiziksel kilit açma gereksinimi aynen korunur.

## 9. Uygulama ajanı için kesin iş sırası

**Birinci iterasyon sınırı P0–P6’dır.** P7 ve sonrası aynı planın sonraki teslimleridir. `O` donanımsız uygulanabilir, `F` fiziksel kanıt gerektirir. Dosya adı yanındaki “yeni” bir öneridir. Bu belgede kod oluşturulmadı.

### P0 — Hedefi ve onayı işlemle bağla · O, F regresyon

**Önkoşul** mevcut iki Rust hedefi. **Kapsam** tüm taşımalarda tek hedef, mevcut kablolu denetimi koruma.

- `C/system-core/src/safety.rs`, `S/policy.rs`, `S/service.rs`, `S/aula_bridge.rs`, `D/src-tauri/src/lib.rs` ve `D/src/api/client.ts` içinde hedef, uç, mod, nesil ve ilgili ayarın beklenen revizyonunu zorunlu yapın. Eski IPC’yi yeni akışa dönüştürün. Eksik bilgiyle yazmayı reddedin.
- Kalıcı önizleme planını Rust üretir. Kanonik hedef, uç, mod, nesil, sağlayıcı, işlem, parametreler, kapsam, önceki değer ve revizyonu bağlayan tek kullanımlık, kısa ömürlü belirteç hazırlayın. Onay ayrı kullanıcı eyleminde tüketilsin. Onay yoksa, süresi geçmişse veya plan farklıysa sıfır aktarım. Telemetri yenilenmesi alakasız ayar planını geçersizleştirmesin.
- `A/session.rs` ve köprüye seçilen gerçek kanal kümesini geçirin. Etkinleştirme ve yenileme dahil tüm özel sorguları politikanın arkasına alın. Önceden güvenliği doğrulanmış kimlik sorgusunu ayrı izin olarak modelleyin. Aynı kimlikte iki aygıtla belirsizse durun.
- Durum kilidini I/O boyunca tutmayın. Oturum başına iptal nesnesi, kanal başına tek sahip ve süresi dolan iş tamamlanana kadar meşgul durumu kullanın. Belirsiz yazmayı otomatik tekrarlamayın.

**Kabul.** `C/system-app/tests/app_integration.rs` içinde eksik/eski nesil, başka hedef, değiştirilmiş değer, onaysız veya tekrar kullanılan belirteç ve sahte yenileme sıfır özel aktarım üretir. AULA kuru çalışma sıfır I/O, gerçek izinli geri okuma ve geri yükleme davranışı korunur. Son madde fiziksel onaylı teste bağlıdır.

### P1 — Var olan adaptörü yürütülebilir hale getir · O

**Bağımlılık** P0. **Kapsam** bütün kategoriler ve modlar.

- `C/system-core/src/adapter.rs`, `C/system-core/src/capability.rs`, `V/registry.rs`, `V/analyzer.rs`, `S/state.rs` ve `S/service.rs` üzerinde bölüm 8 sözleşmesini kurun. Yalnız `S/control.rs` altında yeni bir yürütme modülü ekleyin. Standart eylem, özel sorgu, geçici ve kalıcı etkiyi ayırın. `S/service.rs:714–746` içinde genel `write_unlocked` kararı tüm profilin `Verified` olmasına bağlı. Standart ses ve ışık için doğrulamayı seçili uç, işlem ve Windows erişimi üzerinden yapın. Örneğin erişilebilir bir mikrofonun düzeyini okuyup mute yetkisini doğrulamak üretici profilini doğrulamaz. Marka bilinmese de bu tek denetim açılabilir.
- Tauri ile `C/system-cli/src/main.rs` aynı planlama/uygulama yolunu kullansın. `D/src/api/systemcore.ts`, `D/src/types/systemcore.ts` ve `D/src/utils/capabilityGate.ts` tiplerini güncelleyin. AULA komutlarını köprüde çevirin. Cihaz adıyla dallanmayı ortak servisten çıkarın.

**Kabul.** İki sentetik marka aynı tipli eylemi farklı sahte uçlarda çalıştırır. Adaptör değişince çekirdek veya istemci değişmez. `Supported` olan okuma tek başına yazma açmaz. Bir aygıtta ses ile ışık birlikte sunulabilir.

### P2 — Eylem için gerekli imzayı tamamla · O, F

**Bağımlılık** P1. **Kapsam** HID, BLE, Classic, alıcı. Bu iş yalnız güvenli yürütme için gereken verilerle sınırlıdır.

- `C/system-discovery/src/candidates.rs`, `W/hid.rs`, `C/system-transport/src/windows_hid.rs`, `S/service.rs`, `V/profile_schema.rs` ve `V/matcher.rs` içinde bölüm 7’deki alanları taşıyın. `profiles/schema/` altında V2 ekleyin. V1 okuma uyumunu saklayın. VID/PID çiftinin yarısını, uçlar arası birleştirilmiş yapay imzayı ve çakışan yazma kapsamını reddedin.
- `S/storage.rs` ve `S/diagnostics.rs` içinde katalog değişimini tutarlı yapın. Tanı çıktısında serbest metni kontrollü kodlara indirin. Bilinmeyen UUID ve parmak izini varsayılan paylaşım dışında tutun. `W/bluetooth.rs` ile mevcut standart pil doğrulayıcısını, yalnız doğru hizmette okunabilir durum alanı bulunduğunda şarj bilgisi için genişletin.

**Kabul.** Aynı VID/PID’de yanlış ID, yön, uzunluk, mod veya revizyonla üretici işlemi açılmaz. F87 örnek verisi 20/20/0 ve `0x13` imzasını korur, USB adaptörüne düşmez. Geçersiz pil değeri ve eksik şarj alanı bilinmiyor kalır. Silinen profil yeniden başlatma gerektirmeden kaybolur.

### P3 — Gerçek ses çıkışı ve mikrofon kontrolü · O, F

**Bağımlılık** P1. P2 ile paralel olabilir. **Kapsam** Windows’ta görünen kulaklık, hoparlör, mikrofon ve USB ses aygıtları. İlk fiziksel aday ULTIMA.

- `W/audio.rs` içinde seçili `IMMDevice` üzerinden `IAudioEndpointVolume` açın. `QueryHardwareSupport`, skaler düzey ve mute al/ayarla, geri oku ve değişiklik bildirimi uygulayın. `C/system-transport/src/audio.rs` ve `D/src/features/audio/` yeni dar arayüz ve panel olsun. Windows özelliklerini gerekiyorsa mevcut Cargo manifestinde etkinleştirin.
- Render ve capture ayrı hedeflerdir. Varsayılan çıkışı kendiliğinden değiştirmeyin. Mikrofonu kendiliğinden açmayın. Kaydırıcı olaylarını birleştirin. Donanım sessiz anahtarı ile Windows mute eşitliği varsayılmasın. Uç kaybolunca başka uca geçmeyin.

**Kabul.** İki uçlu taklitte yalnız seçilen uç değişir. Fiziksel denemede başlangıç değerini alıp kullanıcı seçimiyle küçük değişiklik yapın, Windows karıştırıcısı ve geri okumayı karşılaştırın, başlangıcı geri getirin. Mikrofon testi kişisel ses kaydetmeden yapılır. Donanım EQ’su açılmaz.

### P4 — Windows LampArray ile gerçek ışık ve ses tepkisi · O, F

**Bağımlılık** P1, P2’nin uç bağlama kısmı. **Kapsam** Windows’un LampArray sunduğu cihazlar.

- `W/lighting.rs`, `C/system-transport/src/lighting.rs` ve `S/lighting.rs` yeni modüller. Platform manifestine `Devices_Lights` özelliğini ekleyin. `GetDeviceSelector` ve `FromIdAsync` ile seçilen diziye bağlanın. `IsAvailable` ve `AvailabilityChanged` üzerinden sahiplik kaybında durun. Sistem ayarlarını zorla değiştirmeyin.
- `D/src/features/lighting/` genel paneline sabit renk, parlaklık, tek basit efekt ve ses seviyesi tepkisi ekleyin. Lamba sayısı, renk desteği, programlanabilirlik, konum ve tuş indekslerini denetleyin. Eşleme yoksa tuş ızgarası sunmayın. `MinUpdateInterval` altında güncelleme göndermeyin. Son kare dışındakileri atın.
- `W/audio.rs` seviye üretimini paylaşın. `A/reactive.rs` içindeki 87 tuş varsayımını ortak motora taşımayın. AULA’nın çalışan akışını ayrı çıktı olarak koruyun.

**Kabul.** Sahte iki diziyle yanlış hedef ve sahiplik kaybından sonra sıfır gönderim. Fiziksel cihazda renk, parlaklık ve bir ses tepkisi görülmeli. API başarı sonucu tek başına optik doğrulama sayılmaz. Arka plan ve cihaz hafızası vaadi yok.

### P5 — Kablosuz aileyi yalnız kayıt üzerinde tanı · O, F beklemede

**Bağımlılık** P2, P3/P4’ten bağımsız. **Kapsam** F75/F87 adayları, LE ile alıcı ayrı.

`A/protocol/` içinde yeni, saf kablosuz çerçeve ayrıştırıcı, `C/system-device-aula/tests/` altında sentetik parça testleri ve `research/devices/aula-f87/` altında ayrı mod kanıtları planlayın. `V/analyzer.rs` yalnız genel eksik kanıt nedenlerini sunsun. Aile bilgisi adaptörde kalsın. Üreticiye özel GATT kanalı uydurmayın.

**Kabul.** Geçerli, eksik, sırasız, tekrar, hatalı toplam, yanlış rapor ve 520 baytlık giriş takımları ayrışır. Üretim yolu gönderici kaydetmez. F87 Pro LE belgesi veya izinli iz yoksa bu aşama tamamlanmış sayılır ve yazma kapalı kalır.

### P6 — Ürünleştirme ve ucuz genişleme · O, F

**Bağımlılık** P0–P5. **Kapsam** tüm birinci teslim işlevleri.

`D/src/App.tsx` içinde genel panelleri `aula_snapshot` koşulundan ayırın. `scripts/new-device.ps1` ve `templates/` içine kategori, mod, HID/GATT uç türü, temiz fixture ve olumsuz test üretimi ekleyin. `docs/add-device.md` ve `AI_DEVICE_PROMPT.txt` güvenli akışı anlatsın. `D/package.json` ve `D/src-tauri/tauri.conf.json` mevcut tek EXE yolunu korusun.

**Kabul.** Yeni standart fare veya kulaklık profili örneği ortak Rust koduna dokunmadan hazırlanır ve etkin katalogda görülür. Temiz Windows hesabında bölüm 13 koşulları sağlanır. Gerçek donanım kanıtı olmayan sağlayıcı yalnız test veya deneysel kapalı durumda kalır.

### Sonraki teslimler — aynı sözleşmeyle genişleme

Bunlar ilk iterasyonun kapsamına alınmayacak. Her satırda çevrimdışı uygulama ve olumsuz testler O, fiziksel okuma/yazma ve sürüm kapsamı F’dir. Bir satır kanıt bekliyorsa bağımsız sonraki satıra geçin.

| İş ve bağımlılık | Dosya ve gereken ek | Hedef, doğrulama ve bitiş koşulu |
|---|---|---|
| P7 · P6 · VIA | `V/` altında yeni `via` adaptörü, `profiles/builtin/`, `D/src/features/keyboard/` ve ortak HID taşıması. Sürüm, matris, katman sayısı, keycode sınırı ve geri okuma. | Bir belgelenmiş VIA USB kartı. Önce mevcut haritayı oku. Kullanıcının seçtiği tek güvenli tuşu yedekle, onayla uygula, geri oku ve eski haline getir. Bilinmeyen düzen, kilitli katman veya desteklenmeyen sürümde yazma yok. Makro ve RGB ayrı kanıt ister. |
| P8 · P6 · HID++ 2.0 | `V/` altında yeni `hidpp20`, `C/system-transport/src/windows_hid.rs`, `D/src/features/mouse/`. Sürüm, özellik dizini, sensör, destekli DPI adımı, alıcı yuvası ve yanıt bağlama. | İlk hedef USB G502 HERO türü doğrulanmış bir örnek. Desteklenen DPI değerini oku, tek değişiklik ve geri dönüşü doğrula. Alıcıda iki yuva testi geçmeden alıcı yazması yok. Oran, kalıcı profil ve Bluetooth ayrıca sınanır. |
| P9 · P7 · Vial | Ayrı `V/vial` adaptörü, P7 düzen paneli, sınırlı boyutta cihaz tanımı ayrıştırma ve fiziksel kilit durumu. | Belirli Vial USB kartında tanım ve harita tutarlı. Kilitli durumda korunan yazma reddedilir. Kullanıcının fiziksel onayı sonrasında tek tuş geri dönüş testi geçer. |
| P10 · P6 + P7 düzen paneli · ZMK Studio | `V/zmk_studio`, `W/` ve `C/system-transport/src/` altında ayrı USB seri ve kapsamı kısıtlı GATT RPC kanalları. Mesaj sürümü, kilit, akış, bildirim ve kapanış yönetimi. | Önce Studio etkin USB klavye, sonra aynı aygıtın doğrulanmış BLE hizmeti. Katman oku, mevcut davranışı ata, kaydet ve geri yükle. BLE kanal kaybı veya yeniden kilitlenmede bekleyen plan iptal olur. |
| P11 · P3 + P6 · kulaklık | `V/` altında kanıtlanan tek aile ve `D/src/features/audio/`. Yalnız izinli bağımsız belirtim varsa cihaz pilini ve sidetone’u ekle. | USB veya belirli alıcıyla fiziksel kulaklıkta gerçek aralık, okuma ve geri dönüş kanıtı gerekir. Windows ses düzeyi bu testin yerine geçmez. Kanıt yoksa DSP kapsamı açılmaz. |
| P12 · P4 + P6 · isteğe bağlı OpenRGB | `C/system-transport/src/` altında ayrı, varsayılan kapalı yerel SDK istemcisi. Sürüm anlaşması, sınırlı mesaj boyu, bölge eşleme ve tek sahiplik. | Yalnız kullanıcı zaten sunucu çalıştırıyorsa açık seçimle bağlan. Tek bölge testi, sunucu kapanınca güvenli duruş ve sunucu yokken eksiksiz yerel açılış gerekir. Harici süreç gerektiren özellik ayrı etiketlenir. |

**F87 kablosuz devam koşulu.** P5 sonrasında tam model/mod kanıtı geldiğinde aynı ayrıştırıcıya yalnız belgelenmiş sorgunun planı eklenir. Önce yetkili oturumda salt durum okuması ve bağımsız karşılaştırma, sonra ayrı inceleme ile yalnız geri alınabilir geçici etki. Kalıcı bellek için kaydedilen alanların sınırı, geri okuma, geri yükleme ve yeniden açılış doğrulanmadan kapsam genişletilmez.

## 10. Tek Windows EXE dağıtımı

**Karar.** Birincil çıktı gömülü frontend ve gömülü yerleşik katalogla `aula-desktop-tauri.exe`. Görünen ürün adı SystemCore kalır. `docs/release-windows.md:3–15`, `D/package.json:9–10` ve `D/src-tauri/tauri.conf.json:28–43` bu iki dağıtım yolunu ayırıyor. `bundle.active` kapalı olduğundan varsayılan derlemenin kurucu ürettiğini varsaymayın.

- **Gömülü.** Windows Core Audio, ön plan LampArray, mevcut HID/GATT, doğrulanmış derlenmiş aileler ve özgün düzenler. Rust, Node, Tauri CLI, üretici uygulaması, yapay zekâ hesabı veya ücretli API gerekmez. WebView2, uygun Windows sürücüsü ve gerekiyorsa eşleme gerekir.
- **Çevrimdışı.** Başlangıçta katalog indirme, ağda cihaz arama veya uzaktan kod yükleme yok. Profil ve kullanıcı tercihleri `%LOCALAPPDATA%/SystemCore` altında kalır. USB/HID tanıma için ağ gerekmez. OpenRGB etkinleştirilirse yalnız yerel makineye açık kullanıcı seçimiyle erişilir.
- **Derlemesiz.** Mevcut `V/profile_schema.rs:144–201` güvenilmeyen JSON’u izinli salt okuma adaptörleriyle sınırlar. Yeni model etiketi ve standart profil çalışma anında yüklenebilir. Görsel düzen yalnız onu yorumlayan mevcut bileşenin desteklediği ölçüde etkilidir. İlk teslimde yeni üretici yazma yetkisi, yeni politika, çerçeve ve çalıştırılabilir kod için yeni sürüm gerekir. İleride imzalı veri paketleri yalnız derlenmiş sınırlar içinde model eşlemesi ekleyebilir. İmza fiziksel kanıt sayılmaz.
- **Paket koşulları.** [WebView2 dağıtımı](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution) uyarınca çalışma zamanı bulunmayan makineler için ikincil [çevrimdışı NSIS kurucusu](https://v2.tauri.app/distribute/windows-installer/) sunun. Kaynak yolu eşleme, gizlilik taraması, lisans listesi, Authenticode imza ve özet kontrolü son çıktıya uygulansın. [SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) uyarısız yürütmeyi garanti etmez. Tek dosya hedefi ilk sürümde arka plan Dynamic Lighting ayrıcalığı sağlamaz.

## 11. Programlama bilmeyen kullanıcı için yeni cihaz akışı

1. **EXE ile başlayın.** Cihazı seçip *Deep Standard Inspect* çalıştırın. Çalışan standart kartları kullanın. “Yalnız USB’de düzenlenebilir” bilgisi varsa o moda geçip cihazı yeniden seçin. Desteklenmeyen moda komut kopyalamayın.
2. **Güvenli özeti alın.** *Sanitized Public Diagnostics* önizlemesini inceleyin. Marka/model alanına yazılmış kişisel isimleri kaldırın. Başka mod için ayrı özet alın. Ham kayıt, tuş içeriği, ses, eşleme ve makro paylaşmayın. Destek talebi için burada durabilirsiniz.
3. **Katkı yapacaksanız** `docs/quickstart-windows.md` ile geliştirme kopyasını hazırlayın ve `scripts/doctor.ps1` sonucunu kontrol edin. `docs/add-device.md`, `templates/profile/standard_ble_battery_keyboard.json` ve `scripts/new-device.ps1` ile başlayın. Betik bugün `17–28,32–50,66–70` satırlarında yerleşik dizine klavye ağırlıklı taslak yazıyor. Bu, çalışan adaptör kaydı oluşturmaz. `V/matcher.rs:7–12` içindeki gömülü listede yer almayan dosyayı standart profil olarak içe aktarın veya inceleme sonrası yerleşik kayda ekleyin.
4. **Doğru dalı seçin.** Standart işlev varsa veriyi düzeltin. Bilinen ailede yeni model için temiz pozitif ve karşı örnek, sınır ve mod tablosu hazırlayın. Yeni davranış için `templates/adapter/minimal_keyboard_adapter.rs` yalnız başlangıçtır. Derlenmiş adaptör, geliştirici incelemesi ve donanım kanıtı gerekir. Son kullanıcıya protokol yazdırmayın.
5. **İsteğe bağlı AI adımı.** `AI_DEVICE_PROMPT.txt` ile ayıklanmış özeti verin. Şu ek yönergeyi kullanın.

> İki modun kanıtını ayrı değerlendir. Var olan aileyle uyuşan ve çelişen alanları kaynak göstererek listele. Yalnız çevrimdışı profil, ayrıştırıcı ve olumsuz test taslağı hazırla. Cihaza bağlanma, yazma izni açma, paket önerme veya kayıt oynatma. Güvenli ilk sorgu kanıtlanmamışsa hangi tek gözlemin eksik olduğunu belirt ve dur.

6. `docs/protocol-verification.md` ve `research/devices/<model>/` altında kanıtı incelemeye sunun. Korunan yerel test kayıtlarından yalnız sentetik örnekleri ve izinli model bilgilerini yayınlayın. **Kullanıcı tarafından bildirildi** ile **bağımsız olarak doğrulandı** durumlarını ayırın.

## 12. Otomatik ve fiziksel doğrulama planı

| Test grubu | Otomatik doğrulama | Fiziksel doğrulama |
|---|---|---|
| Bağ ve izin | `C/system-app/tests/app_integration.rs:186–313,425–544,651–772` üzerine iki özdeş aygıt, aynı alıcıda iki yuva, mod değişimi, yeniden bağlanma, gecikmiş cevap ve onay tekrarı ekle. | İki cihaz arasında seçim ve 10 kopma/bağlanma çevriminde yanlış uçta sıfır etki. Kilit ve eski onay taşınmaz. |
| Protokol | Kaynağı bilinen olumlu örnek, kısa/uzun rapor, yön/ID hatası, yanlış sıra, hatalı toplam, farklı revizyon ve bozuk JSON. Rastgele girdi yalnız saf ayrıştırıcılarda. | İzinli referans cihaz, aynı işlemi bağımsız gözlem ve destekleniyorsa geri okuma. Her mod için ayrı kayıt. |
| BLE ve alıcı | Erişim reddi, adres yedeği, iki benzer komşu, bayat önbellek, çoklu pil, 0 ve 100 geçerli, 101 geçersiz. Özel yazma ve izinsiz abonelik sıfır. | Referans F87 Pro LE’de standart pil ve tanı korunur. Yazı girişi kesilmez. HOGP reddi diğer kanalı yanlışlıkla destekli yapmaz. ULTIMA alıcı piline sahte değer atanmaz. |
| Ses ve ışık | Sahte COM uçları, sahiplik kaybı, güncelleme aralığı, birleştirilen kaydırıcılar, kuyruk sınırı, iptal sonrası gönderim yok. | Bir render, bir capture ucu ve bir gerçek LampArray. Windows değeri, görünür ışık, odak kaybı ve geri dönüş kaydı. Mikrofon izinsiz açılmaz. |
| Kablolu AULA | `C/system-device-aula/tests/aula_pipeline.rs` simülatörüyle plan, sayfa maskesi, değişmeyen ayar, yedek doğrulama, kısmi hata ve geri yükleme. | Yalnız açık izinli mevcut test kapsamı. Deney öncesi kayıt, seçili tek değişiklik, geri okuma, geri dönüş ve korunan alan karşılaştırması. Başarısız geri yüklemede daha fazla yazma durur. |
| Gizlilik ve tek dosya | Denetimli sahte kimlikleri ad, UUID, sürüm, hata ve tanıya enjekte et. Paylaşımda sıfır sızıntı. Eski ve yeni şema birlikte sınanır. | Temiz standart kullanıcıda internet ve geliştirme araçları olmadan başlatma. İkinci açılışta seçim korunur, yazma izni korunmaz. |

**Doğrulama türü sonuçta açık olmalı.** Yalnız aktarım başarısı, protokol kabulü, geri okunan değer, gözlenen fiziksel sonuç ve güç döngüsü sonrası kalıcılık ayrı alanlardır. Geri okunamayan geçici ışık için optik sonuç gerekir. Geri dönüşü belirsiz kalıcı özellik bu aşamada kapalıdır.

## 13. Yayın kabul koşulları

- `AGENTS.md` bölüm 7 ve 8 uyarınca kök workspace ile bağımsız Tauri hedefinde uygun format, tüm hedefler için check, uyarısız Clippy, test ve derleme kapıları geçsin. `D/` altında `npm run test:gate` ve `npm run build` ile üretim EXE kontrolü kaydedilsin. Canlı testleri otomatik çalıştırmayın.
- Bilinmeyen veya belirsiz cihazda sıfır özel gönderim. Yalnız standart ve açıkça izinli okuma. Kuru çalışmada sıfır donanım aktarımı. Aynı komutun geçersiz, eski ve ikinci onay denemelerinde sıfır yazma.
- Bağlantı kesildiğinde kuyruk boşalmalı. Bekleyen sürücü çağrısı çözülmediyse yeni çağrı reddedilmeli. Zaman aşımı kullanıcıya belirgin sonuç vermeli. Sistem denetimi ve yazı girişi korunmalı.
- `scripts/scan-privacy.ps1` ile kaynak ve son dağıtım çıktısı taranmalı. Yayımlanan örneklerin veri hakları, sürüm ve üçüncü taraf bildirimleri kayıtlı olmalı.
- Her duyurulan özellik için en az bir gerçek referans cihaz, mod, revizyon, Windows sürümü, tarih ve sonuç olmalı. Doğrulanmamış yeni işlev kapalı kalabilir. Yanlış hedef, geçmiş işlev kaybı, yetkisiz kalıcı yazma, özel veri sızıntısı veya kurtarma hatası sürümü durdurur.

## 14. Kaçınılmaz sınırlar

Windows’un [sistem kullanımına ayırdığı klavye ve fare koleksiyonları](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/top-level-collections-opened-by-windows-for-system-use) özel yönetim kanalını saklayabilir. Yönetici yetkisi, izinli bir protokol veya firmware özelliği yaratmaz. Özel kanalın hiç sunulmaması, yalnız kabloyla yapılandırma, ayrı donanım kilidi, şifreli oturum ve üreticiye özel doğrulama gerçek sınırlardır. Cihaz sürücüsünü değiştirmek, firmware yüklemek veya güvenlik kontrollerini aşmak bu ürünün çözüm yolu değildir.

**Fiziksel olarak açık kalan konular** F87 Pro LE’de F75 biçiminin hangi işlemler için geçerli olduğu, ULTIMA mikrofon ve çıkış uçlarının hangi modlarda ayrı sunulduğu, yerel referansların LampArray desteği ve VIA/HID++ test cihazlarının revizyonlarıdır. Bunlar mimariyi yeniden açmaz. Her biri ilgili destek satırını sınırlar.

## 15. Uygulama istemine aktarılacak son kararlar

**Görev sınırı P0–P6.** Mevcut dizini, Tauri kimliğini, iki Rust hedefini ve çalışan kablolu özellikleri koru. Araştırma denetimlerini genel IPC’ye taşıma. Tek politika üzerinden parametreli eylem çalıştır. İlk yeni ürün denetimleri Windows çıkış/mikrofon ve ön plan LampArray olsun. BLE pilini ve kablosuz aile kanıtını geliştir. F87 Pro LE özel gönderimini kapalı tut. Sonraki aileleri P7–P12 sırasında ele al.

**Durma kuralı.** Aile başına birincil belge, kaynak uygulaması ve hedef örnek karşılaştırmasından güvenli semantik çıkmıyorsa eksik kanıtı tek satırda kaydet. Yeni tarama, paket denemesi veya mimari yeniden tasarım başlatma. Donanımsız işleri bitir, doğrulanmamış özelliği kapalı bırak. Teslimde değişen dosyaları, gerçekten çalıştırılan testleri, model/mod/eylem tablosunu ve bekleyen fiziksel doğrulamaları ayrı bildir.
