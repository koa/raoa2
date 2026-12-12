# Architektur-Strategie: Konzepte und Überlegungen

Stand: 2026-12-12. Das Dokument sammelt Überlegungen und Messdaten für die Weiterentwicklung von raoa2.
Es ist eine Diskussionsgrundlage und keine Entscheidung. Jede Aussage ist gekennzeichnet:

- **[gemessen]** in der Testumgebung gemessen (Messmethode siehe Abschnitt 4)
- **[Code]** aus dem Quelltext abgelesen
- **[Angabe]** vom Betreiber genannt
- **[Hypothese]** Vermutung, noch nicht belegt

## 1. Ziele und Randbedingungen

- Die GraphQL-API zwischen Client und Server bleibt. Sie ist der Vertrag, über den sich Teile austauschen lassen. [Angabe]
- Die primären Daten bleiben in Git-Strukturen: einfach zu sichern und zu synchronisieren. [Angabe]
- Eine Implementierung in Rust ist denkbar, um Performanceprobleme zu lösen. [Angabe]
- Hauptanwendungsfall: Fotos einer Veranstaltung mit wenig Aufwand auf den lokalen Server hochladen und
  möglichst schnell für die Anwender verfügbar machen (weitgehend erreicht). [Angabe]
- Zwei Instanzen: eine mobile (`photos.lkw...`, Mobilfunk, im Ausland knapper Traffic) und eine öffentliche
  (`photos.teamkoenig.ch`). Beide speichern auf derselben CephFS-Storage-Class. [Angabe]
- Große Auslandsveranstaltungen: 10 000 bis 15 000 Fotos und 20 bis 200 Videos, typisch 40 bis 80 GB. [Angabe]
- Import: spätestens am selben Abend auf den lokalen Server, manchmal auch mitten am Tag. [Angabe]
- Bandbreite vor Ort: 5 bis 30 MBit, stark schwankend. Ziel: **100 GB Traffic pro Veranstaltung** sollen
  ausreichen. [Angabe]
- Die Originale werden aus Sicherheitsgründen weiterhin **während der Veranstaltung** hochgeladen und gesichert.
  Über die Mobilfunkstrecke gehen dann nur die Originale (ca. 80 GB), **Vorschauen werden nie synchronisiert, sondern
  am Ziel neu erzeugt** (der Transfer plus Erzeugung auf dem grossen Server ist oft schneller als die Erzeugung der
  Video-Vorschauen auf dem kleinen mobilen Server). [Angabe] Die 100 GB sind knapp, Wiederholungen nach Abbrüchen
  darf es kaum geben. Vorschau-Traffic fällt nur dort an, wo Betrachter sie abrufen (Strecke zu den Betrachtern, nicht
  zwingend die Event-Leitung). [Rechnung, Annahme]
- Betrachter brauchen zu 99 % nur die Vorschauen. Originale laden sie nur bei besonders gelungenen Fotos. [Angabe]
- Gleichzeitige Nutzer: meist höchstens 3 bis 4. [Angabe] Das ist eine kleine Last, die Anforderungen liegen bei
  Albumgröße und Übertragung, nicht bei Nutzerzahl.
- Beispiel „WM Le Pin 2025“: Von Montag bis Freitagnachmittag lief es gut. Bis Sonntag wurden die Fotos immer mehr
  und das Internet immer langsamer. Teilweise wurde aus dem Pressezentrum direkt nach `photos.teamkoenig.ch`
  hochgeladen und dann in die andere Richtung synchronisiert, damit die Fotos schneller verfügbar waren. [Angabe]

## 2. Was bleiben soll

- Git als Quelle der Wahrheit mit einem abgeleiteten, jederzeit neu aufbaubaren Index. [Angabe]
- Das GraphQL-Schema: 11 Queries, 17 Mutations, 1 Subscription, 24 Typen, dazu 5 REST-Endpunkte für Thumbnail,
  Original, Video-Thumbnail, Zip und Import. [Code]
- Das Rechtemodell Team → Alben: Gruppen entsprechen überwiegend Teams, direkte Rechte für Personen sollen
  vermieden werden. [Angabe]

## 3. Probleme und vermutete Ursachen

Die Probleme stammen aus `known-issues.md`. Die Ursachen sind teils belegt, teils Hypothesen.

| Problem | Vermutete Ursache | Beleg |
|---|---|---|
| `git clone` bricht ab (`early EOF`) | Ein einziges Pack von 71 bis 74 GB muss als Ganzes durch eine HTTP-Verbindung. Git kennt kein Resume für Clones. | Packgröße [gemessen], Resume [Hypothese] |
| Clone großer Alben langsam | Packs enthalten unkomprimierbare Medien (Verhältnis 0,96 bis 0,99). Das Packen kostet Zeit und bringt nichts. | [gemessen] |
| Clone mit vielen losen Objekten langsam | Bis 20 000 lose Objekte in einem Verzeichnis. | [Angabe], eigene Erfahrung des Betreibers |
| Analyse fehlender Bilder langsam | Pro Datei wird ein Objekt im Pack geöffnet und der Thumbnail-Bestand über Verzeichnislisten auf CephFS geprüft. Der Aufwand wächst mit der Albumgröße statt mit der Änderung. | JGit 6,4 bis 15 ms pro Objekt, bis 235 s pro Album [gemessen], Poller [Code] |
| Original-Download mit Timeout | Das Objekt wird erst aus dem Pack gelesen, bevor Daten fließen. Auf Ceph kommt die Latenz dazu. | [Hypothese], Durchsatz [gemessen] |
| Zähe Start beim Import | JVM, Elasticsearch und Kubernetes-Jobs pro Album. Die JVM selbst startet schnell (Viewer 2,7 s, Koordinator 1,9 s lokal). | [gemessen] lokal, Ursache in Prod [Hypothese] |
| Video-Hardwarebeschleunigung | Gerätezugriff im Job (`squat.ai/video`). | [Code], Ursache [Hypothese] |
| Login nur mit Google | Alle 438 Konten laufen über `accounts.google.com`. | [Code] / Metadaten |
| Sync per Cron und Shell | Kein Resume, keine Prioritäten, bricht bei neuen Fotos ab. | [Angabe] |

## 4. Datenlage

**Messumgebung:** Sandbox mit Elasticsearch 8.15.5 lokal, `/photos` auf CephFS (dieselbe Storage Class wie Prod).
Die Messungen sind Größenordnungen, keine Lastmessungen. Page-Cache und andere Last wurden nicht kontrolliert.

### 4.1 Alben (Git-Objekte)

| Album | Dateien | Pack | Commits | Blobs: Median / p99 / max |
|---|---|---|---|---|
| WM Lipica 2011 | 7 027 | 74,4 GB (1 Pack) | 184 | 11,2 MB / 20,4 MB / 788 MB |
| Frauenfeld 2026 | 15 641 | 71,0 GB (1 Pack) | 13 | 4,3 MB / 5,2 MB / 1 880 MB |
| Panter Klassenlager 2016 | 333 | 0,5 GB | 7 | |
| Glasfaser, Abwasser 2026 | 521 | 2,1 GB | 16 | |

- Alle Alben sind gepackt, es gibt keine losen Objekte. [gemessen]
- Dateitypen in Lipica: 4 617 NEF, 2 225 JPG, 84 XML, 79 Videos (51 FLV, 28 MKV). [gemessen]
- Kompression im Pack (Größe im Pack / Rohgröße): Lipica 0,99, Frauenfeld 0,96. [gemessen]

### 4.2 Zugriff auf Git-Objekte (JGit, Ceph)

| Messung | Lipica (7 027 Dateien) | Frauenfeld (15 641 Dateien) |
|---|---|---|
| Repository öffnen und HEAD auflösen | 145 ms | 128 ms |
| Baum rekursiv lesen | 4 ms | 5 ms |
| Größe pro Datei abfragen | 6,4 ms pro Datei, 45 s gesamt | 15,0 ms pro Datei, 235 s gesamt |
| Zufällige Originale lesen (12 Blobs) | 97 MB mit 122 MB/s | 51 MB mit 75 MB/s |

- Der Baum ist praktisch gratis. Der Aufwand liegt im Zugriff auf einzelne Objekte im Pack.
- Die Latenz pro Objekt ist bei Frauenfeld mehr als doppelt so hoch wie bei Lipica. Mögliche Ursachen
  (größeres Pack, kalter Cache auf Ceph, andere Verteilung der Objekte im Pack) habe ich nicht getrennt. [Hypothese]
- Die Größen-Abfrage entspricht `Poller.isValidEntry` (öffnet jedes Objekt nur, um zu prüfen, dass es nicht leer ist; läuft zudem zweimal pro Durchlauf). Details und Korrektur in `problem-analyse.md`. [Code]
- Mit rund 4 Minuten allein für die Größen-Abfrage eines Albums ist die Analyse fehlender Thumbnails (Abschnitt 3)
  damit der Größenordnung nach erklärt.
- Einzelmessung pro Album, Page-Cache nicht kontrolliert. Die Messung liegt als `docs/benchmarks/JBench.java` bei.
  Vergleich mit `git`-CLI und gitoxide: offen.

### 4.3 Code

| Modul | Zeilen Java | Testdateien |
|---|---|---|
| raoa-viewer | 3 239 | 0 |
| raoa-libs | 2 284 | 0 |
| raoa-libs-elastic | 1 717 | 2 |
| raoa-job-coordinator | 796 | 1 |
| raoa-media-processor | 640 | 1 |
| Angular-Client (produktiv) | 9 578 (TypeScript) | |
| Rust/Yew-Client (Ersatzversuch) | 3 538 (Rust) | |

Das Backend ist klein, aber praktisch ungetestet. Für jeden Umbau fehlt damit ein Sicherheitsnetz, siehe Abschnitt 6.

### 4.4 Elasticsearch

Elasticsearch dient als reiner Dokumentenspeicher: Zugriff über `findByAlbumId`, `findById`, `listUsers` und ähnliche
Repository-Methoden, `findByEntryCountGreaterThan` ist die einzige Bereichsabfrage. Es gibt keine Volltextsuche und
keine Aggregationen im Index, die Keyword-Zählung macht Java-Code (`AlbumStatisticsCollector`). [Code]
Lokal fiel die enge Kopplung von Client- und Serverversion auf (8.18-Client gegen 8.15-Server: fehlende Felder bei
Point-in-Time und Health-Check). [gemessen]

### 4.5 Metadaten-Repository (`.meta.git`)

Nur Zahlen, ohne personenbezogene Daten ausgewertet.

- 433 Benutzer, 257 Gruppen, 469 Alben in Rechten. 693 Dateien, 29,5 MiB, rund 130 000 Commits. [gemessen]
- Alle Authentifizierungen über Google, 2 Superuser, **8 Editoren**. [gemessen]
- 374 Benutzer sind in mindestens einer Gruppe (höchstens 6). Gruppen entsprechen Teams. [gemessen, Angabe]
- 148 Benutzer haben trotzdem direkte Albumrechte (zusammen 1 135, maximal 276 pro Person). Das ist ein
  Altbestand, den der Betreiber vermeiden will. [gemessen]
- In den letzten 2 000 Commits sind rund 72 % „update group“. Die Änderungen sind klein (Median 2 Zeilen). [gemessen]
  Ursache ist das Frontend-Feature „Gruppen von Swiss Equestrian updaten“: Es liest die Ranglisten aller Alben mit
  hinterlegter ID und trägt vergessene Teams als berechtigte Viewer ein. [Angabe] Ob dabei pro Gruppe ein eigener
  Commit entsteht und ob Läufe ohne Änderung ebenfalls committen, habe ich nicht geprüft.

### 4.6 Veranstaltungsprofil und Traffic-Budget

**Zusammensetzung heutiger Alben** [gemessen]

| Album | JPG | MP4 | RAW |
|---|---|---|---|
| Frauenfeld 2026 | 15 606 (64,9 GB, Ø 4,2 MB) | 33 (9,1 GB, Ø 275 MB) | keine |
| Glasfaser, Abwasser 2026 | 519 (2,3 GB, Ø 4,4 MB) | keine | keine |
| Panter Klassenlager 2016 | 330 (0,5 GB, Ø 1,6 MB) | keine | keine |

Heutige Veranstaltungen bestehen aus Kamera-JPEGs und wenigen, großen Videos (12 % des Volumens in 33 Dateien).
RAW (NEF) kommt nur in dem alten Album Lipica vor.

**Importrhythmus** [gemessen], Commits von Frauenfeld 2026 (Zeiten UTC):

| Tag | Importe (Dateien) |
|---|---|
| 21. Mai | 104 (08:39), 129 (19:41) |
| 22. Mai | 1 359 (07:56), 1 736 (10:19), 1 479 (12:33), 3 034 (15:35), 63 (17:53) |
| 23. Mai | 4 785 (13:18), 2 950 (16:30) |

Es sind 9 Importe in drei Tagen mit 63 bis 4 785 Dateien. Der größte umfasst bei Ø 4,2 MB rund 20 GB in einem Commit
(Rechnung). Auffällig: 7 735 der 15 639 Dateien (49 %) wurden am letzten Tag importiert, passend zum Bericht aus
Le Pin.

**Vorschaugrößen** [gemessen]: Die Pipeline erzeugt pro Eintrag vier JPEG-Größen (100, 800, 1 600, 3 200 px), bei
Videos zusätzlich MP4. Gemessen an Glasfaser (519 JPG, Ø 4,4 MB, ähnlich wie Frauenfeld) sowie an einer Stichprobe aus
Lipica (21 JPG Ø 2,7 MB, 17 NEF):

| Größe | JPG Glasfaser (Ø 4,4 MB) | JPG Lipica (Ø 2,7 MB) | NEF Lipica |
|---|---|---|---|
| 100 px | 36,5 KB | 33 KB | 3 KB |
| 800 px | 131,7 KB | 104 KB | 67 KB |
| 1 600 px | 350,2 KB | 259 KB | 208 KB |
| 3 200 px | 996,1 KB | 739 KB | 692 KB |
| Summe in % des Originals | 34,5 % | 41,5 % | 7,3 % |
| ohne 3 200 px in % des Originals | 11,8 % | 14,5 % | 2,1 % |
| nur 100 und 800 px in % des Originals | 3,8 % | | |

Die Größe der Video-Vorschauen ist nicht gemessen (in meinen Testläufen entstanden keine).

**Rechnung** (aus den genannten Randbedingungen und den Glasfaser-Größen, keine Messung des Gesamtvorgangs)

Übertragungszeit der Originale, wenn die Leitung durchgehend voll genutzt wird:

| Datenmenge | 5 MBit | 15 MBit | 30 MBit |
|---|---|---|---|
| 40 GB | 17,8 h | 5,9 h | 3,0 h |
| 80 GB | 35,6 h | 11,9 h | 5,9 h |

Vorschauen für 15 000 Fotos à 4,4 MB: 100 und 800 px zusammen 2,5 GB, bis 1 600 px 7,8 GB, alle vier Größen 22,7 GB.
Die 3 200-px-Stufe macht allein 66 % des Vorschauvolumens aus.

Hinweis: Vorschauen werden zwischen den Instanzen nicht übertragen, sondern am Ziel aus den Originalen erzeugt
[Angabe]. Auf der Strecke mobil → Ziel liegen damit nur die Originale (80 GB); die Vorschau-Zahlen oben und
die Szenarien unten betreffen den Traffic zu den Betrachtern bzw. gelten nur, falls man Vorschauen doch übertragen
wollte (z. B. wenn die Erzeugung am Ziel zu langsam wäre).
**100 GB reichen auf der Event-Leitung nur, wenn jedes Byte der Originale genau einmal übertragen wird und
abgebrochene Übertragungen nicht neu beginnen.** Bei Le Pin (über 100 GB) reicht das Ziel auch dann nicht. Bei 40 GB bleibt reichlich Spielraum.

Die Beobachtung aus Le Pin passt dazu: Wenn der Sync erst gegen Ende läuft und die Leitung schlechter wird, staut sich
alles. Bei 15 MBit im Schnitt wären 80 GB in rund 12 Stunden Leitungszeit übertragbar. Das passt in die Woche, wenn der
Transfer von Montag an im Hintergrund läuft.

**Video-Vorschauen** [gemessen an einem Video, siehe 4.7]: Die Pipeline schreibt pro Größe ein MP4. Bei einem
1080p-Video (100 MB) sind die Stufen 100 px 0,8 %, 800 px 11,2 %, 1 600 px 34,5 % und die höchste Stufe (volle
Auflösung, 1 920 px) 51,9 % des Originals. Alle Stufen zusammen sind so groß wie das Original (98 %).

**Szenarien für ein Frauenfeld-ähnliches Event** (15 606 Fotos, 33 Videos mit 9,1 GB, Originale 74 GB; Rechnung aus
den gemessenen Verhältnissen):

| Was über die Mobilfunkstrecke geht | Volumen |
|---|---|
| Fotos bis 1 600 px + Videos bis 800 px | 8,1 + 1,1 = **9,2 GB** |
| Fotos bis 1 600 px + Videos bis 1 600 px | 8,1 + 4,2 = **12,3 GB** |
| alle Vorschaustufen (Fotos 23,6 GB, Videos 9,0 GB) | 32,6 GB |
| alle Vorschaustufen + alle Originale | 106,6 GB, über dem Ziel |

Überholt (Stand der Anforderungen): Die Originale müssen während der Veranstaltung doch übertragen werden (Sicherung),
Vorschauen werden am Ziel erzeugt. Die Szenarien oben gelten nur für die Alternative „Vorschauen übertragen, Originale
später“ (Risiko: Originale lägen zunächst nur auf der mobilen Instanz) und bleiben als Vergleich stehen.

### 4.7 Kosten der JPEG-Verarbeitung

**Gesamtpipeline des Projekts (Media-Processor, lokal)** [gemessen]: Das Album Glasfaser (519 JPG, 2,3 GB) wurde vom
Koordinator gefunden und vom Media-Processor verarbeitet. Alle vier Größen waren nach 180 s geschrieben:
**2,9 Fotos pro Sekunde** bei rund 130 bis 140 % CPU (zwei Stichproben, also etwa 1,3 Kerne, im Schnitt
0,5 Kernsekunden pro Foto). Die Originale kamen von CephFS, die Thumbnails gingen auf die lokale Platte (in Prod
liegen sie auf einem anderen Speicher). Hochgerechnet auf 15 000 Fotos sind das rund 87 Minuten mit dieser Auslastung.
Videos sind nicht gemessen.

**Einzelne Verkleinerungen mit ImageMagick und ffmpeg als Stellvertreter** [gemessen]: 10 Fotos aus Frauenfeld
(4 512 × 3 008 px, 13,6 MP, Ø 4,4 MB), ein Thread, Prozessstart (5 ms) enthalten.

| Zielgröße | Vollständig dekodieren | Shrink-on-load |
|---|---|---|
| 100 px | 301 ms | 35 ms |
| 800 px | 309 ms | 98 ms |
| 1 600 px | 384 ms | 385 ms (kein Gewinn) |
| 3 200 px | 625 ms | |

- Shrink-on-load bedeutet, dass der JPEG-Decoder direkt auf 1/2, 1/4 oder 1/8 der Größe dekodiert. Das beschleunigt
  die kleinen Stufen um das 3- bis 9-Fache. Ab 1 600 px bringt es hier nichts mehr.
- Meine erste Hochrechnung aus diesen Einzelmessungen (1,6 s pro Foto für vier getrennte Dekodierungen, 6,7 Stunden
  für 15 000 Fotos auf einem Thread) war rund dreimal zu pessimistisch. Die Pipeline des Projekts braucht 0,5 Kernsekunden
  pro Foto für alle vier Stufen und dekodiert offenbar nicht für jede Stufe neu.
- Folgerung: Die JPEG-Rechenzeit ist für ein Event von 15 000 Fotos kein Engpass, sondern gut eine Stunde auf rund
  1,3 Kernen, und sie lässt sich über mehr Kerne verkürzen (Zahl der Kerne in Prod offen, Abschnitt 7). Der Gewinn von
  Shrink-on-load wäre gering, weil die kleinen Stufen nur einen Bruchteil der Zeit ausmachen. Der Aufwand liegt bei
  Videos und bei der Übertragung, nicht bei JPEGs. [Rechnung, Videos ungemessen]

**Videos (Pipeline-Code und Messung)**

Der Code ([Code], `DefaultProcessor.createVideoThumbnails`) startet pro Größe nacheinander (Parallelität 1) einen
`ffmpeg` für das Standbild und einen für die komplette Transkodierung. Das sind vier Dekodierungen und vier
Kodierungen pro Video. Beim Standbild steht `-ss` hinter `-i`, ffmpeg dekodiert dann alles bis zur Position (ein
Drittel der Dauer). Bei Bildern dekodiert die Pipeline dagegen nur einmal (`ImageIO.read`) und schreibt alle Größen in
einer Schleife.

Messung mit `ffmpeg`/libx264 (Preset `faster`) auf einem 1080p60-Video (H.264, 25 MBit/s, 31,5 s, 100 MB), nur CPU,
Hardwarebeschleunigung war nicht verfügbar. [gemessen]

| Stufe | CPU-Zeit | Ausgabe |
|---|---|---|
| 100 px | 16,8 s | 0,8 MB (0,8 %) |
| 800 px | 35,2 s | 11,2 MB (11,2 %) |
| 1 600 px | 86,6 s | 34,4 MB (34,5 %) |
| volle Auflösung (1 920 px) | 115,3 s | 51,7 MB (51,9 %) |
| Summe der vier Läufe | 253,8 s | |
| nur Dekodieren | 12,4 s | |
| ein Lauf, einmal dekodieren, vier Ausgaben (`split`) | 219,2 s | |
| vier Standbilder, `-ss` nach `-i` (heute) | 22,3 s | |
| vier Standbilder, `-ss` vor `-i` | 1,9 s | |

- **Einmal dekodieren spart nur rund 13 %** der CPU-Zeit (219 statt 251 s), denn das Dekodieren ist mit 12,4 s nur
  etwa 5 % der Gesamtzeit. Die Kosten stecken in der Kodierung der großen Stufen: 1 600 px und die volle Auflösung
  machen zusammen 80 % der CPU-Zeit.
- Die volle Auflösung ist eine Neukodierung in der Auflösung des Originals und erzeugt eine Datei halb so groß wie das
  Original. Sie ist für Betrachter, die nur Vorschauen brauchen, der teuerste und am wenigsten nötige Schritt.
- `-ss` vor `-i` macht die Standbilder 12-mal billiger, bei längeren Videos wächst der Unterschied mit der Dauer.
  Das ist eine Änderung an einer Stelle im Code.
- Rund 4 Kernminuten für ein 100-MB-Video bedeuten bei proportionalem Verlauf für 33 Videos mit zusammen 9,1 GB etwa
  6 Kernstunden (91 × 254 s). Fotos brauchen für 15 600 Stück etwa 2 Kernstunden (0,5 s pro Foto, 4.7). Videos sind
  mit einem Achtel des Volumens also der größere Teil der Rechenzeit. [Rechnung, Annahme: Dauer proportional zur
  Dateigröße, gleiche Codecs]
- Die Messung gilt für libx264 auf CPU. Hardware-Encoder (VAAPI, NVENC) habe ich nicht getestet, weil keine verfügbar war.

## 5. Konzepte

### 5.1 Originale getrennt von den Metadaten speichern

Git hält Struktur, Kommentare, Metadaten und pro Datei einen Hash. Die Originale liegen als Dateien unter ihrem Hash.

- Vorteile: Übertragung und Auslieferung pro Datei, mit Range-Requests und Resume. Auslieferung ohne Entpacken.
  Sicherung bleibt einfach (rsync).
- Nachteil: Ein einzelner `git clone` ist nicht mehr die vollständige Sicherung. Dafür braucht es ein Sync-Werkzeug.
  Das ist die zentrale Designentscheidung.
- Wichtig nach den Erfahrungen mit losen Objekten: Der Store darf nicht aus Tausenden Dateien in einem
  Verzeichnis bestehen. Große Originale (wenige, Median 4 bis 11 MB) können einzelne Dateien in
  Fan-out-Verzeichnissen sein. Kleine Dateien (Thumbnails, Metadaten) gehören gebündelt in Segmente.
- Variante, falls Originale in Git bleiben: ein Pack pro Upload-Batch statt eines Riesenpacks oder loser Objekte
  (`receive.unpackLimit=1`, `pack.window=0`, geometrische Neupackung im Hintergrund, Multi-Pack-Index).
  Das Resume-Problem bleibt dabei teilweise bestehen.

### 5.2 Inkrementelle Verarbeitung

Der Koordinator vergleicht nur den Baum zwischen dem zuletzt indexierten Commit und HEAD. Ob ein Thumbnail existiert,
entscheidet ein Lookup nach Hash in einer Tabelle statt Verzeichnislisten auf Ceph und Objektzugriffe pro Datei.
Der Aufwand wächst dann mit der Änderung, nicht mit der Albumgröße. Das ist unabhängig von Rust und wohl der größte
Einzelgewinn. [Hypothese, gestützt durch 6,4 bis 15 ms pro Objekt]

### 5.3 Sync als Protokoll

Jede Instanz zieht neue Commits und danach die fehlenden Blobs (Originale). Vorschauen werden nicht übertragen,
sondern nach dem Eintreffen der Originale am Ziel erzeugt; der Sync hat daher nur eine Reihenfolge der Originale
(z. B. nach Aufnahmezeit oder Wichtigkeit), keine Vorschau-Priorität. Das läuft resumable, idempotent und auch während eines Uploads.
Es ersetzt die Cron- und Shell-Skripte.

**Messung: Abbruch-Verhalten von Git gegen den Viewer-Endpunkt (JGit `GitServlet`)** [gemessen]
Testaufbau: Teilalbum mit 296,3 MB in 54 Blobs, Drosselung auf 10 MB/s per Proxy, Verbindungsabbruch nach 12 s,
Treiber wiederholt automatisch.

| Variante | gesendet gesamt | Mehrverkehr | Packs |
|---|---|---|---|
| ein grosser `git fetch` (Abbruch nach 70,9 MB: 0 Blobs behalten, 70,7 MB `tmp_pack` unbrauchbar) | 391,8 MB | +95,5 MB | 2 |
| Batches à 10 Objekte (je 55 bis 100 MB) | 385,5 MB | +89,2 MB | 8 |
| Batches nach Bytes, Ziel 16 MB | 297,2 MB | +0,9 MB | 25 |
| Batches nach Bytes, Ziel 4 MB | 295,0 MB | ca. 0 MB | 46 |

- Ein einzelner Fetch ist innerhalb des Laufs nicht fortsetzbar: bricht er ab, ist das angefangene Pack verloren.
  Bereits abgeschlossene Fetches werden nie erneut gesendet (Negotiation).
- Objektweise Synchronisation geht mit dem bestehenden Server, nur zwei Repo-Config-Zeilen
  (`uploadpack.allowfilter true`, `uploadpack.allowAnySHA1InWant true`, dann bietet JGit `fetch=filter`), ohne
  Codeänderung: `git clone --bare --filter=blob:none` (0,2 s, 313 KiB), danach fehlende Blobs aufzählen
  (`git rev-list --objects --missing=print`) und per `git fetch origin <oids>` in **byte-begrenzten** Batches holen.
  Verlust pro Abbruch höchstens ein Batch. Batches nach Objektanzahl taugen nicht, da Blobs bis zu Zehnern MB gross sind.
- Preis: viele kleine Packs (regelmässig zusammenführen, `git repack`/geometrisch), übrig gebliebene `tmp_pack_*`
  aufräumen, Batch-Overhead je Request, Authentifizierung per Basic/temporäres Passwort. Prioritäten lassen sich
  über die Reihenfolge der OIDs steuern (z. B. neueste oder markierte Fotos zuerst).
- Alternativen: kleinere Import-Commits (z. B. höchstens 500 Dateien oder 2 GB; Frauenfeld hatte einen Commit mit
  4 785 Dateien, ca. 20 GB); `git bundle` je Batch über resumable HTTP/rsync (Resume auf Bytes-Ebene); inhaltsadressierter
  Blob-Store mit HTTP-Range (siehe 5.1).
- Erfahrung [Angabe]: Kleinere Commits wurden früher bevorzugt, bis laufende `git pull` vom Heim- zum Mobil-Server
  abbrachen, vermutlich im Zusammenspiel mit `git repack` (Pack wird während der Übertragung ersetzt) [Hypothese,
  nicht geprüft]. Das gleiche Risiko hätte `git fetch <oids>` bei laufendem Repack. „WM Le Pin 2025" wird über 100 GB gross.

**Konzept: eigenes Blob-Sync-Protokoll neben Git** (ein einfacher `git clone` bleibt für Backups über „Synchronisieren" erhalten)
- Commits und Trees per Git (partieller Fetch ohne Blobs, Sekunden).
- Blobs per eigenem Endpunkt nach Objekt-ID (`GET /blob/<oid>`, Range), unabhängig von Pack-Dateien und damit
  unempfindlich gegen Repack. Abbruchverlust nur die Bytes seit dem letzten Stand; Prüfung per SHA-1 am Ende.
- Warteschlange der Originale mit Reihenfolge (Vorschauen entstehen am Ziel), läuft schon während des Uploads, drosselbar.
- Empfänger schreibt Packs gebündelt (z. B. `git fast-import`, ca. 1 GB je Pack), keine losen Objekte. [ungetestet]
- Range auf zlib-komprimierten Pack-Daten heisst auf dem Server entpacken und überspringen (CPU bei grossen Videos). [ungemessen]
- Traffic-Ziel neu formulieren: die Originale sind der Verkehr auf der Event-Leitung. Sie laufen mit der verfügbaren
  Bandbreite, drosselbar. Die Vorschauen entstehen am Ziel, sobald ein Original eingetroffen ist.
- **Abgebrochene `tmp_pack_*` lassen sich retten** [gemessen]: `git -C <repo> unpack-objects < tmp_pack_XXXX` schreibt alle
  vollständig angekommenen Objekte als lose Objekte und endet mit `fatal: early EOF`. Test: 96,9 MB tmp-Datei ergaben
  18 Objekte, 70,8 MB ergaben 13 Objekte (60,4 MB, ca. 85 %), `git fsck` ohne Fehler; danach `git repack`. Nur mit
  Nicht-Delta-Blobs getestet (Deltas gegen fehlende Basis wären nicht rettbar). Der Sync sollte vor jedem Fetch
  vorhandene `tmp_pack_*` so verarbeiten. Damit ist auch ein einzelner grosser Fetch nicht mehr komplett verloren.
- Betrachter nutzen teils dieselbe Leitung wie der Upload; ihr Traffic ist gegenüber den Originalen vernachlässigbar [Angabe].
- Offen: Verhalten bei sehr vielen Batches (Zehntausende Objekte) und Repack-Kosten; Test gegen Frauenfeld/Le Pin.

### 5.4 Upload bei Veranstaltungen („ingest-first“)

1. Blob und Commit sofort schreiben.
2. Zuerst die kleinen Stufen (100 und 800 px) erzeugen und publizieren. Sie machen bei Fotos nur 3,8 % und bei
   Videos 12 % des Originalvolumens aus und sind in Minuten übertragbar. Die Pipeline schafft bei Fotos 2,9 Stück
   pro Sekunde für alle Stufen (4.7). Die Reihenfolge nach Stufen statt nach Foto ist noch nicht umgesetzt oder gemessen.
3. Größere Stufen (1 600 px) im Hintergrund.
4. Vorschauen nicht synchronisieren, sondern am Ziel aus den Originalen erzeugen, sobald diese ankommen
   (Originale werden während der Veranstaltung übertragen).

Mehrfach dekodieren vermeiden:

- **Fotos:** Die Pipeline dekodiert schon nur einmal. Möglich wäre zusätzlich ein Dekodieren in halber Größe
  (Shrink-on-load), wenn die 3 200-px-Stufe wegfällt oder erst bei Bedarf entsteht: Dann genügt für 1 600, 800 und
  100 px ein einziger Dekodierlauf auf halber Auflösung. Diesen Gewinn habe ich nicht in der Java-Pipeline gemessen.
- **Videos:** Ein einziger `ffmpeg`-Lauf mit `split` und mehreren Ausgaben dekodiert einmal und schreibt alle Größen
  (gemessen: 13 % weniger CPU, 4.7). Größer sind andere Hebel: die höchste Stufe weglassen oder erst bei Bedarf
  erzeugen (45 % der CPU, Datei halb so groß wie das Original), bei Videos nur ein Standbild statt eines MP4 mit
  100 px, `-ss` vor `-i` und Hardware-Encoder, falls vorhanden.
- Das ist eine Frage der `ffmpeg`-Aufrufe und unabhängig von der Sprache (Java oder Rust).

Die frühere Idee, die eingebettete Vorschau aus NEF-Dateien zu ziehen, trifft nur auf RAW zu. Die heutigen Alben
bestehen aus JPEGs (4.6) und profitieren nicht davon.

Die 3 200-px-Stufe ist bei Fotos mit 66 % das größte Vorschauvolumen (4.6). Ob sie vorab nötig ist oder erst beim
Aufruf erzeugt werden kann, ist eine Produktentscheidung mit direktem Einfluss auf Rechenzeit und Traffic.

### 5.5 Index

Weil Elasticsearch nur als Dokumentenspeicher dient (4.4), reicht ein eingebetteter, aus Git neu aufbaubarer Index
(SQLite oder ein Key-Value-Store). Das entfernt eine Betriebskomponente, die Versionskopplung und die Startzeit.
Die Metadaten (4.5) passen vollständig in den Speicher, Rechteprüfungen brauchen dann keine Datenbankabfrage.
Die Feinheiten der Abfragen in den Mutations habe ich nicht geprüft.

### 5.6 Rust

- Sinnvoll: Git-Zugriff und Baumvergleich (gitoxide), Medienverarbeitung, Streaming-Auslieferung. Dazu ein statisches
  Binary mit schnellem Start und wenig Speicher, das auch auf der mobilen Box läuft.
- Hilft nicht: die Latenz des Speichers (Ceph), die Video-Hardwarebeschleunigung (ffmpeg/VAAPI, Erkennung und
  CPU-Fallback) und der Index.
- Vorgehen: schrittweise hinter dem unveränderten GraphQL-Schema. Zuerst Media-Worker und Dateiauslieferung, später
  der GraphQL-Server. Das Backend ist mit rund 8 700 Zeilen überschaubar.
- Voraussetzung: Vertragstests gegen das Schema. Ohne sie ist ein Austausch Teil für Teil nicht prüfbar.

### 5.7 Login und Frontend

- Login: generisches OIDC (Keycloak, Authentik) und Einladungen oder Passkeys für Gäste ohne Google-Konto. Das
  temporäre Passwort existiert bereits. Das Rechtemodell Team → Alben bleibt, nur der Zugang für Externe fehlt.
- Frontend: Der Angular-Client ist produktiv im Einsatz. Der Rust/Yew-Client war ein Versuch für einen Ersatz, das
  Scrollen in großen Alben funktioniert dort noch nicht zufriedenstellend. [Angabe] Das passt zu den bekannten
  Problemen des Angular-Clients beim Wechsel zwischen Album und Einzelbild. Beide Clients zeigen Alben mit
  10 000 bis 15 000 Bildern. Ein Ansatz wäre ein kompakter, vom Server gelieferter Zeitleisten-Index pro Album
  (Id, Zeit, Maße) mit virtualisierter Anzeige. [Hypothese] Ob die Anzeige oder die Datenmenge pro Abfrage das
  Problem ist, habe ich nicht untersucht.

## 6. Vorgeschlagene Reihenfolge

1. **Messen:** Messungen aus Abschnitt 7 abschließen, die Hypothesen prüfen.
2. **Sicherheitsnetz:** Vertragstests gegen das GraphQL-Schema und die REST-Endpunkte.
3. **Inkrementelle Analyse** mit Hash-Lookup (5.2). Geringes Risiko, unabhängig vom Rest.
4. **Blob-Store und Sync-Protokoll** (5.1, 5.3) mit Entscheidung zur Sicherungsstrategie.
5. **Rust-Media-Worker und Dateiserver**, danach Index und GraphQL-Server.
6. **Login und Frontend** (5.7).

## 7. Offene Messungen und Fragen

Noch zu messen:

- `git`-CLI und gitoxide im Vergleich zu JGit (Baum, Größen, Streaming eines großen Originals). Dabei klären, ob die
  hohe Latenz pro Objekt (6 bis 15 ms) am Pack, an Ceph oder an JGit liegt.
- Videos mit Hardware-Encodern (VAAPI, NVENC), mehrere Videos und andere Codecs (gemessen wurde ein H.264-Video
  auf CPU, 4.7).
- Schreibpfad beim Import: erzeugt JGit lose Objekte oder Packs? `git count-objects -v` auf Prod-Repositories.
- Das Album „WM Le Pin 2025“ nach dem Clone: typisches Beispiel einer großen Veranstaltung.
- Ob das Update der Swiss-Equestrian-Gruppen pro Gruppe committet und ob Läufe ohne Änderung ebenfalls committen.

Fragen an den Betreiber:

- Ressourcen der Prod-Knoten (CPU, Speicher, Video-Hardware) und der mobilen Instanz.
- Wie wird heute zwischen den Instanzen synchronisiert (Richtung, Auslöser, Wiederholung bei Abbruch)? Wie viel des
  100-GB-Budgets geht heute durch Wiederholungen verloren?
- Brauchen Betrachter vor Ort die Originale oder reichen Vorschauen bis 1 600 px? Welche Stufen werden wirklich
  aufgerufen?

## 8. Annahmen und Unsicherheiten

- Die Messumgebung ist nicht Prod (Sandbox mit 24 Kernen und 124 GB Speicher). Der Speicher ist dieselbe CephFS-Klasse, die
  absoluten Zahlen gelten aber nur der Größenordnung nach.
- Die Medienverarbeitung lief lokal auf CPU, ohne die Hardwarebeschleunigung von Prod.
- Gemessen wurde mit JGit in der heutigen Version des Projekts, nicht mit der Konfiguration von Prod.
- Alle Hypothesen sind als solche markiert und sollten vor einer Entscheidung geprüft werden.
