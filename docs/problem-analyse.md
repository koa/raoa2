# Analyse der bekannten Probleme

Grundlage: `known-issues.md`, der Code und die Messungen aus `architektur-strategie.md`.
Einstufung je Problem:

- **A = einfacher Bug** (Ursache im Code gefunden, kleine Korrektur).
- **B = Ergänzung im aktuellen Code** (Verhalten fehlt oder ist ungünstig gelöst, Umbau im bestehenden Stack genügt).
- **C = Rust-Umbau hilft** (die Ursache liegt in Laufzeit, Speicher, Prozessmodell oder Protokoll).

Sicherheit der Aussage: **[gemessen]** am laufenden System, **[Code]** durch Lesen des Codes, **[Hypothese]** nicht
geprüft. Nichts davon wurde im Browser oder in der Produktivumgebung reproduziert.

## Übersicht

| # | Problem | Einstufung | Aufwand | Sicherheit |
|---|---|---|---|---|
| 1 | Analyse fehlender Vorschauen bei grossen Alben extrem langsam | **A** | klein | [gemessen] + [Code] |
| 2 | Autocommit beim Import greift nur nach Abbruch und Fortsetzen | **A** | klein | [Code] |
| 3 | Abgelaufenes JWT: leere Medien im Cache, Anfragen-Flut | **A** (+ B für Token-Erneuerung) | klein / mittel | [gemessen] + [Code] |
| 4 | Nur Google-Login-Knopf bei nicht erreichbarem Server | **A** | klein | [Code] |
| 5 | Autoadd-Datum beim Anlegen von Alben nicht übernommen | **A oder B** (Ursache offen) | klein | [gemessen] teilweise |
| 6 | Videos werden komplett heruntergeladen statt gestreamt | **B** | mittel | [gemessen] + [Code] |
| 7 | HW-Beschleunigung der Video-Skalierung funktioniert meist nicht | **B** | mittel | [Code] |
| 8 | Download von Originalen läuft oft in den Timeout | **B** (Ursache offen) | klein bis mittel | [gemessen] teilweise |
| 9 | Download ganzer Listen oder Alben fehlt | **B** | mittel | [Code] |
| 10 | Synchronisation mobil ↔ öffentlich (Cron und Shell) | **B**, optional **C** | gross | [gemessen] |
| 11 | `git clone` grosser Alben bricht ab und ist langsam | **B**, optional **C** | mittel bis gross | [gemessen] teilweise |
| 12 | Login nur mit Google | **B** | mittel bis gross | [Code] |
| 13 | Filter gehen von Album- zu Einzelansicht verloren | unklar | ? | [Hypothese] |
| 14 | Position beim Wechsel Album ↔ Einzelfoto stimmt nicht | unklar | ? | [Hypothese] |
| 15 | Import startet zäh, bricht ab, bis mehrere Viewer laufen | unklar (B oder C) | ? | [Hypothese] |

## A: einfache Bugs

### 1. Analyse fehlender Vorschauen (`Poller.isValidEntry`)
- **Ursache** [Code]: `Poller.isValidEntry` (`raoa-job-coordinator/.../Poller.java`, Zeile 363) öffnet **jedes** Medienobjekt
  mit `readObject(...)` und liest `getSize()`, nur um zu prüfen, dass die Datei nicht leer ist (`s > 0`).
  Ein Git-Blob ist genau dann leer, wenn seine Objekt-ID der der leeren Blob-ID `e69de29bb2d1d6434b8b29ae775ad8c2e48c5391`
  entspricht. Das Öffnen ist also überflüssig.
- **Messung** [gemessen]: Diese Abfrage kostet 6,4 ms (Lipica) bis 15,0 ms (Frauenfeld) pro Datei, zusammen 45 s
  beziehungsweise 235 s je Durchlauf. Der Baum selbst zu lesen kostet 4 bis 5 ms.
- **Verdoppelung** [Code]: `allCurrentMediaFiles` ist ein kalter `Flux`. Er wird zweimal abonniert (zuerst für die
  Menge gültiger Dateien, dann für die Prüfung der Verarbeitung). Dadurch läuft die teure Prüfung pro Album-Durchlauf
  zweimal.
- **Korrektur**: ID mit der leeren Blob-ID vergleichen und den Flux nur einmal auslesen (`cache()` oder zuerst
  `collectList`). Erwartung: die 4 Minuten bei Frauenfeld schrumpfen auf den Baum-Lauf plus die Prüfung der
  Vorschau-Dateien.
- **Umgesetzt** (Commit „check only presence of media objects in the poller“): `isValidEntry` vergleicht die ID mit der
  leeren Blob-ID und prüft sonst nur, ob das Objekt vorhanden ist (`has()`, Index-Abfrage). Der Flux wird einmal
  gelesen und das Ergebnis geteilt. Bei einem fehlenden Objekt (zum Beispiel bei einem Teil-Clone) bleibt das
  bisherige Verhalten erhalten: der Eintrag zählt als ungültig.
- **Messung** [gemessen, `docs/benchmarks/Check.java`, 12. Dezember 2026, gleiche Maschine, Alben auf CephFS]:

  | Album | Dateien | Baum lesen | neue Prüfung (alle Dateien) | alte Prüfung (Mittel über 300 Dateien) |
  |---|---|---|---|---|
  | Lipica | 7 027 | 23 ms | 9 ms | 48,7 ms pro Datei |
  | Frauenfeld | 15 641 | 48 ms | 6 ms | 20,8 ms pro Datei |
  | Le Pin | 19 289 | 28 ms | 8 ms | 18,5 ms pro Datei |

  Die alte Prüfung lag damit bei hochgerechnet rund 6 Minuten (Frauenfeld) und 6 Minuten (Le Pin) pro Durchlauf, im
  Poller zweimal. Sie war bei diesem Lauf langsamer als in der früheren Messung (6,4 und 15,0 ms), was für wechselnde
  Last auf CephFS spricht (Proben von nur 300 Dateien am Anfang des Baums). Die neue Prüfung braucht
  unabhängig davon unter 10 ms je Album. Gemessen ist die Prüfung allein, nicht der ganze Poller-Durchlauf (dort
  kommen die Prüfung der Vorschau-Dateien und die Elasticsearch-Abfragen dazu, siehe nächster Punkt).
- **Zweiter Posten** [Code]: `entryAlreadyProcessed` fragte pro Eintrag Elasticsearch (`loadEntry`), obwohl die Einträge
  des Albums vorher schon als Map geladen wurden. Das waren 15 000 bis 19 000 Einzelabfragen pro Durchlauf.
- **Umgesetzt**: Die geladene Map wird verwendet, die Dateiprüfung entfällt, sobald die XMP-Datei nicht mehr passt.
  Ändert sich ein Eintrag während des Durchlaufs, erkennt der nächste Durchlauf das über die neue Albumversion.
  Test lokal: Album angefasst (neuer Commit), eine Vorschau gelöscht: der Poller hat genau 1 von 518 Dateien neu
  verarbeitet.
- **Gewinn** [gemessen, nur eine Grenze]: Eine einzelne Abfrage nach einer ID kostet an der lokalen Elasticsearch
  0,56 ms (500 Abfragen, direkt über HTTP). Das ergibt für Le Pin rund 11 Sekunden pro Durchlauf als **untere** Grenze.
  In der Produktion liegt Elasticsearch hinter dem Netzwerk und Spring Data kommt dazu, der Gewinn ist dort
  grösser, aber ich habe ihn dort nicht gemessen.

### 2. Autocommit beim Import
- **Ursache** [Code]: Der Schalter „Commit“ je Album (`commitAfterUpload`) hängt am Statistik-Eintrag des Albums und ist
  nur sichtbar, wenn dieser Eintrag existiert (`*ngIf="uploading"` im Karteneintrag). Die Einträge entstehen aber in
  `updateUploadStats()`, und das läuft vor dem Upload (da gibt es noch nichts) und danach. Beim ersten Upload eines
  neuen Albums gibt es während des Uploads keinen Eintrag und keinen Schalter, und am Ende ist `commitAfterUpload`
  falsch. Nach einem Abbruch gibt es schon hochgeladene Dateien, damit existiert der Eintrag, der Schalter erscheint
  und die Funktion arbeitet. Das deckt sich mit der Beobachtung in `known-issues.md`.
- **Umgesetzt** (zweiter Schritt): Zuerst gab es einen Schalter für die ganze Seite, weil es während des Uploads keine
  Albumkarte gab. Die eigentliche Ursache war, dass `updateUploadStats()` erst nach dem letzten Upload lief. Jetzt wird
  die Statistik nach jeder hochgeladenen Datei aufgefrischt (sofort, wenn das Album noch nicht angezeigt wird, sonst
  höchstens alle 3 Sekunden und nie parallel). Die Albumkarte erscheint mit der ersten zugeordneten Datei, und der
  Schalter „Nach dem Upload committen“ sitzt wieder je Album (nur während des Uploads sichtbar). Der Schalter für die
  ganze Seite ist entfernt. Nur gebaut, nicht im Browser ausprobiert.
- **Zusammenhang mit der Commit-Grösse**: Der Commit fasst alle hochgeladenen Dateien eines Albums zusammen. Ein Limit
  oder ein Commit je Teilmenge (zum Beispiel höchstens 500 Dateien) sitzt am selben Ort (`commit()`).

### 3. Abgelaufenes JWT
- **Server** [gemessen]: Ohne oder mit ungültigem Token antworten `/rest/**` mit **401 und leerem Body**. Ein nicht
  berechtigtes Album ergibt 404.
- **Client** [Code]: `DataService.fetchImage` und `fetchVideo` fangen **jeden** Fehler ab und versuchen es bis zu
  10 Mal. Bei 401 sind das 10 Anfragen pro Bild, bei einem Raster mit vielen Bildern eine Flut.
  Im Bildpfad steht `cache.put(...)` **vor** der Prüfung des Content-Types, im Videopfad ebenfalls. Antwortet
  irgendeine Zwischenstelle mit 200 und falschem Inhalt, landet das im Cache. Ob das die „leeren Medien“ erklärt, habe ich
  nicht nachgewiesen.
- **Token-Erneuerung** [Code]: Der Interceptor setzt den Header nur, wenn das Token gültig ist, sonst geht die Anfrage
  ohne Token raus. `setupAutomaticSilentRefresh()` ist auskommentiert, obwohl `access_type: offline` angefordert wird.
- **Umgesetzt (A)**: Typ und Länge werden geprüft, bevor `cache.put` läuft. Bei Fehlern 4xx (zum Beispiel 401) wird
  nicht mehr wiederholt. Bei einem 401 zeigt die App höchstens einmal pro Minute die Meldung „Die Anmeldung ist
  abgelaufen“ mit einem Knopf „Anmelden“.
- **Offen (B)**: Das Token im Hintergrund erneuern (Refresh), damit die Meldung gar nicht erst nötig ist.

### 4. Login-Knopf ohne Server
- **Ursache** [Code]: `AppConfigService.loadAppConfig()` holt `/config` ohne Fehlerbehandlung (der `googleClientId`
  kommt von dort). `LoginPage.ngOnInit` ruft `initoAuth()` ohne `try/catch`. Fehlt die Konfiguration, ist
  `OAuthService` nie konfiguriert, aber der Knopf wird angezeigt und tut nichts.
- **Zusatzfund** [Code]: Eine fehlgeschlagene Konfigurationsabfrage blieb im Cache, auch ein späterer Versuch
  hätte nie geklappt.
- **Umgesetzt**: Fehler werden abgefangen, die Seite zeigt „Der Server ist nicht erreichbar“, der Knopf ist
  deaktiviert, und alle 10 Sekunden (oder per Knopf) wird neu versucht. Der Fehlerfall wurde nicht im Browser
  nachgestellt.

### 5. Autoadd-Datum beim Anlegen
- **Server** [gemessen]: `createAlbum` gefolgt von `updateAlbum(autoadd: …)` direkt danach funktioniert, das Datum ist
  sofort lesbar (als Administrator im lokalen Test).
- **Wahrscheinliche Ursache** [Code]: Der Client sendet `createAlbum` und danach sofort `updateAlbum`. Die Albumliste
  eines Viewers ist bis zu 5 Minuten zwischengespeichert (`MAX_REPOSITORY_CACHE_TIME` in `BareAlbumList`) und
  `createAlbum` leert nur den Cache der Instanz, die den Aufruf bekam. Landet `updateAlbum` auf einer anderen
  Instanz, findet sie das Album nicht und antwortet `null` ohne Fehler. Mit einer einzelnen Instanz (mein Test)
  tritt das nicht auf. Das passt zu „normalerweise nicht übernommen“ bei mehreren Viewern, ist aber nicht in der
  Produktion nachgewiesen.
- **Weitere Punkte im Client** [Code]:
  - Das Ergebnis der Mutation wird nicht geprüft. Beide Mutationen setzen `canUserManageUsers` voraus, sonst liefern sie
    `null` ohne Fehler, die Karte „Album erstellen“ wird aber auch Editoren angezeigt.
  - Die Rückmeldung (Toast) hat `duration: 10`, also 10 Millisekunden, und ist praktisch unsichtbar.
- **Umgesetzt**: `createAlbum` nimmt jetzt optional `autoadd` entgegen und speichert es im selben Aufruf (additive
  Schema-Änderung, alte Aufrufe bleiben gültig, lokal getestet). Der Client benutzt das und entfällt das zweite
  `updateAlbum`. Der Client prüft das Ergebnis, der Toast dauert 5 Sekunden und die Karte „Album erstellen“ erscheint nur für
  Benutzer mit der Berechtigung `canManageUsers`.
- **Nicht gelöst**: Derselbe 5-Minuten-Cache gilt für die Zuordnung hochgeladener Dateien zum Album per Zeitfenster
  (`autoadd`-Index). Wer unmittelbar nach dem Anlegen hochlädt, kann auf einer Instanz landen, die das Album noch
  nicht kennt. Das habe ich nur im Code gesehen.

## B: Ergänzungen im aktuellen Code

### 6. Videos streamen
- **Server** [gemessen]: `original` und `thumbnail` antworten auf `Range` mit **206**, die Ausgabe ist für Streaming
  geeignet. Die MP4-Vorschauen werden mit `-movflags +faststart` erzeugt [Code].
- **Client** [Code]: `fetchVideo` lädt das ganze MP4 per XHR als Blob. Ein `<video src="…">` kann keinen
  `Authorization`-Header senden.
- **Umgesetzt (Variante B, signierte Links)**: `AlbumEntry.videoStreamUri(maxLength)` liefert einen Link mit Ablaufzeit
  (6 Stunden) und HMAC-Signatur über Album, Eintrag, Art und Grösse. `videothumbnail` akzeptiert diesen Link ohne
  Anmeldung. Jeder Viewer-Pod prüft ihn selbst, es gibt keinen gemeinsamen Zustand. Alle Pods brauchen denselben
  Schlüssel: `raoa.viewer.media-url-secret`, sonst wird er aus dem Google-Client-Secret abgeleitet, das alle Pods
  schon haben. Ohne beides gilt ein zufälliger Schlüssel pro Pod und es erscheint eine Warnung.
- **Getestet** [gemessen, lokal]: ohne Login mit Signatur 200, `Range` 206 mit `Content-Range`, verfälschte Signatur,
  andere Grösse und veränderte Ablaufzeit je 403, Signatur auf anderem Endpunkt und Zugriff ohne Signatur 401, Zugriff mit
  Login unverändert 200. Acht Unit-Tests für die Signatur (zwei Instanzen mit demselben Schlüssel, Ablauf,
  Bindung an Album, Eintrag und Grösse). **Nicht getestet**: Wiedergabe in einem echten Browser, Safari/iOS und
  der Weg durch den Ingress (Pufferung von Range-Antworten).
- **Client**: Ein bereits gespeichertes Video (Offline-Sync oder früher abgespielt) wird weiter aus dem Speicher
  abgespielt, auch ohne Netz. Sonst wird gestreamt. Bekommt der Client keinen Link, lädt er das ganze Video wie bisher.
  Download und Teilen laden weiter komplett.

### 7. Hardware-Beschleunigung
- **Beobachtung** [Code]: Der ffmpeg-Aufruf (`DefaultProcessor.scaleVideo`) enthält `-hwaccel auto` und
  `-hwaccel_output_format auto`, aber **keinen Encoder** (`-c:v …`). Dadurch wird höchstens dekodiert, das Kodieren
  läuft in Software (Standard `libx264`), und das ist der grosse Teil der Rechenzeit: 12 s Decode gegenüber 254 CPU-Sekunden
  gesamt bei einem 31-Sekunden-Video [gemessen].
  Mit `-hwaccel_output_format` bleiben die Frames im GPU-Speicher, der CPU-Filter `scale=` kann damit je nach
  Treiber scheitern. Im Helm-Chart habe ich keine Gerätefreigabe (`/dev/dri`, GPU) gefunden.
- **Ergänzung**: Beim Start prüfen, welche Encoder verfügbar sind (`h264_vaapi`, `h264_nvenc`, `h264_qsv`), passende
  Filter (`scale_vaapi`) verwenden, Gerät im Pod freigeben und bei Fehler automatisch auf Software zurückfallen
  (das Muster steht mit `adjustDimension` schon im Code). Zusätzlich die Stufen nur einmal dekodieren, das spart
  laut Messung nur 13 %.

### 8. Timeouts bei Originalen
- **Messung** [gemessen, lokal, 4,7 MB-Foto]: erster Abruf 0,57 s bis zum ersten Byte, wiederholter Abruf 0,14 s.
  Das erklärt „der zweite Versuch klappt“ nur der Richtung nach (kalter Zugriff auf die Pack-Datei).
- **Code** [Code]: Pro Abruf läuft `filenameOfObject`, das den gesamten Baum durchläuft (bei Frauenfeld
  15 000 Einträge), dazu Metadaten aus Elasticsearch. Der Zugriff auf das Blob selbst ist ein Strom aus JGit.
  `lastModified()` liefert immer die aktuelle Zeit, so greifen bedingte Anfragen nur über den ETag.
- **Offen**: Warum bei grossen Videos (um 275 MB) ein Timeout entsteht. Bei 75 bis 122 MB/s sind das 2 bis 4 s, es
  fehlt also noch etwas. Verdächtig sind Pufferung im Ingress (die Antwort wird erst weitergereicht, wenn sie
  vollständig ist) und die Zeit bis zum ersten Byte bei kaltem Cache. Das lässt sich in der Produktivumgebung mit
  `curl -w` (Zeit bis zum ersten Byte, Gesamtzeit) an einem grossen Video prüfen.
- **Ergänzung**: Dateiname nicht mehr über den Baum suchen (steht im Index), Range unterstützen (geht bereits, siehe
  6), Client mit Fortsetzen statt Wiederholen.

### 9. Download von Listen und Alben
- **Bestand** [Code, inzwischen ersetzt durch `POST /rest/album-download/{id}`, siehe CLAUDE.md]: `GET /rest/album-zip/{id}` gab es. Er packt nur die 1600-px-Vorschauen, nimmt keine Auswahl,
  läuft synchron mit blockierenden Aufrufen und hat keine Grössenangabe. Im UI ist der Knopf auskommentiert.
- **Ergänzung**: Liste von Einträgen annehmen, Originale oder Vorschaustufe wählen, ZIP ohne Kompression
  (JPEG und MP4 lassen sich nicht weiter packen), streamend ausliefern, Grösse vorab anzeigen. Der Zugriffs-Token
  aus 6 wird auch hier gebraucht, weil der Browser den Download direkt startet.

### 10. Synchronisation und 11. `git clone`
- **Fehlerbild** [`known-issues.md`]: Nach `remote: Counting objects` und `Finding sources` bricht `curl` mit
  `HTTP/2 stream … INTERNAL_ERROR` ab. Die `remote:`-Zeilen kommen von JGit. Der Abbruch geschieht im Proxy- oder
  Ingress-Teil, nachdem JGit den Pack-Strom beginnt.
- **Gemessen** [siehe `architektur-strategie.md` §5.3]: Ein abgebrochener Fetch verwirft das angefangene Pack,
  Batches nach Bytes verlieren fast nichts, `git unpack-objects` rettet vollständige Objekte aus `tmp_pack_*`.
- **Hypothesen**: Der Ingress beendet lange Antworten (Zeit- oder Pufferlimit), ein Viewer-Pod wird währenddessen
  ersetzt, oder ein Repack ersetzt Packs während der Übertragung (deine Erfahrung mit kleinen Commits).
  Als schneller Versuch bietet sich `git -c http.version=HTTP/1.1 clone …` an.
- **Ergänzung B**: Teilweiser Clone ohne Blobs, danach Blobs in Byte-Batches holen (zwei Zeilen Server-Config,
  `uploadpack.allowfilter` und `uploadpack.allowAnySHA1InWant`); für den Sync mobil → Heim ein eigenes Blob-Protokoll mit
  Range, siehe §5.3 dort.
- **Kompression**: Medien packen sich fast nicht (0,96 bis 0,99 [gemessen]). Packs für Medienalben ohne Kompression und
  ohne Delta-Suche zu erzeugen, spart CPU beim Zählen und Schreiben. Mit einem Bitmap-Index (JGit kann ihn) sollte auch die
  Zählphase kürzer werden. Beides habe ich nicht gemessen.
- **C (optional)**: Ein schlanker Rust-Dienst für Blob-Sync und Git-Zugriff (zum Beispiel mit `gitoxide`) würde auf dem
  kleinen mobilen Server weniger Speicher und keine JVM brauchen. Das Problem der Abbrüche löst er aber nicht von allein,
  das ist eine Protokollfrage.

### 12. Login
- **Stand** [Code]: Nur OIDC mit Google. Der Server prüft das JWT und bildet die Identität aus Issuer und `sub`.
- **Ergänzung**: Allgemeiner OIDC-Anbieter (konfigurierbare Issuer, zum Beispiel Microsoft, Keycloak), Einladungslinks
  mit E-Mail oder Passkeys. Der Server ist über `jwk-set-uri`/Issuer weitgehend vorbereitet; das Nutzermodell
  braucht dann mehrere `authentications` je Nutzer. Das Feld `User.authentications` gibt es im Schema, der Client
  fragt es nicht ab.

## Unklare Fälle

### 13 und 14. Filter und Position (Album ↔ Einzelansicht)
- **Was ich im Code gesehen habe** [Code]: Die Albumansicht übergibt die Filter als Query-Parameter an die
  Einzelansicht (`goToAlbumEntry`), diese liest sie mit `parseFilterParams` und baut Vorgänger- und Nachfolger-Karten
  einmalig in `refreshSequence()`. URL-Änderungen in beiden Ansichten laufen über `location.replaceState`, also am
  Router vorbei. Position und Filter liegen so nur in der URL, der Router weiss nichts davon.
- **Nicht gefunden**: Eine Stelle, an der die Filter verloren gehen. Mögliche Kandidaten sind der Rückweg
  (`location.back()`), die Ionic-Seitenverwaltung (die Albumseite bleibt im Stack, `ngOnInit` läuft nicht erneut) und das
  Scroll-Ziel (`scrollToTimestamp` sucht Zeile und Block nach dem Zeitstempel, die Blöcke werden erst bei Sichtbarkeit
  gerendert).
- **Nächster Schritt**: Im Browser mit 15 000 Einträgen reproduzieren, danach Test für die Rundreise Filter → URL →
  Filter. Das gehört zur Messung des Scrollens, die schon in `ui-funktionen.md` offen ist.
- **Grundsätzliches** (Zusammenhang mit dem Yew-Versuch): Der Client lädt ganze Alben und rechnet Layout und Filter selbst.
  Das Scroll-Problem im Rust/Yew-Client ist damit eher eine Architekturfrage (alles im Browser, Virtualisierung) als eine
  der Sprache. Ein serverseitiges Zeitfenster (Einträge je Zeitbereich oder Seite) wäre eine **Ergänzung der GraphQL-API**,
  ohne Bruch für den bestehenden Client.

### 15. Zäher Start beim Import
- Ich habe `ImportController` und den Pod-Start nicht untersucht. [Hypothese]: Die JVM braucht beim Start lange und
  der Pod wird zu früh als bereit gemeldet, oder die Lastverteilung schickt Uploads auf frische Pods. Mit Messung der
  Startzeit, `readinessProbe` (erst bereit nach Aufwärmen) und einer Mindestanzahl Replikas liesse sich das prüfen.
  Ein Rust-Dienst würde die Startzeit auf Millisekunden senken, das wäre ein echter Vorteil von **C**.

## Was ein Rust-Umbau wirklich bringen würde

| Wirkt | Wirkt nicht |
|---|---|
| Startzeit und Speicherbedarf der Dienste (15, mobiler Server) | Alle Bugs der Gruppe A (Logikfehler im Client, algorithmisches Problem im Poller) |
| Eigenes Sync-Protokoll ohne JVM, mit feiner Steuerung der Übertragung (10, 11) | Scrollen und Filter im Browser (13, 14), das ist Architektur und DOM |
| Bilder in einem Durchgang dekodieren und mit schnellen Bibliotheken skalieren (2,9 Fotos/s bei ca. 1,3 Kernen heute) | Videos: ffmpeg bleibt der Motor, Hardware-Encoder gehen auch aus Java (7) |
| Gleichmässige Latenz ohne GC-Pausen beim Ausliefern grosser Dateien (8, falls die JVM die Ursache ist) | Login-Anbieter (12) |

Die grössten Gewinne liegen **vor** jedem Umbau: Punkt 1 (Poller), 2, 3, 4 und 5 sind kleine Änderungen im bestehenden Code.
Danach sind 6, 7, 8 und 11 gezielte Ergänzungen. Ein Rust-Umbau lohnt sich zuerst für den Sync- und Transferteil und
die Medienverarbeitung, nicht für das Frontend.

## Empfohlene Reihenfolge
1. `Poller.isValidEntry` und doppelte Abonnements (1), mit Messung vorher und nachher an Frauenfeld und Le Pin.
2. Import-Fehler (2, 5) und Token-Fehler (3, 4) im Client.
3. Messungen in der Produktivumgebung: Originale (8), Importstart (15), Ingress bei Git (11).
4. Streaming-Token (6) und Download-Liste (9) gemeinsam, weil beide denselben Zugriffs-Token brauchen.
5. HW-Encoder (7).
6. Sync-Protokoll (10) als eigener Dienst, bei Bedarf in Rust.
