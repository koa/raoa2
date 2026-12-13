# Up- und Downscaling probleme beim viewer
- **[TEILWEISE: eine Ursache gefunden und behoben, Wirkung in Produktion ungeprüft; der Abbruch mitten im Transfer (Meldung unten) ist damit nicht erklärt]** - Der git-download bricht manchmal mitten drin ab
  - Gefunden (Produktion, 545 Alben, Sync-Skript): Der Git-Server wartet höchstens 10 s auf die Liste aller Alben. Diese wurde alle 5 Minuten verworfen und von der Platte neu gelesen (geschätzt 20 bis 30 s), pro Viewer-Pod. Wer in dem Fenster fragte, bekam einen 500 (`Timeout on blocking read for 10000000000 NANOSECONDS`, `HttpRepositoryResolver`). Zwei Alben schlugen so fehl, die zwei Fehler im Log lagen 10 s auseinander.
  - Geändert: Die alte Liste wird weiter geliefert, während die neue im Hintergrund gelesen wird. Ein neu gestarteter Pod wird erst ready, wenn die Liste gelesen ist. Prometheus: `raoa_album_scan_seconds`, `raoa_album_scan_albums`, `raoa_album_scan_age_seconds`, `raoa_album_scan_failures_total`.
  - Offen: Ob die Meldung unten (`curl 92 … INTERNAL_ERROR`, nach „Counting objects“) dieselbe Ursache hat, ist nicht geklärt, der Text ist älter. Der Cilium-Gateway ist als Ursache weder belegt noch ausgeschlossen.

        Cloning into bare repository 'Frauenfeld 2026.git'...
        remote: Counting objects: 15669, done
        remote: Finding sources: 100% (15669/15669)
        error: RPC failed; curl 92 HTTP/2 stream 7 was not closed cleanly: INTERNAL_ERROR (err 2)
        fatal: early EOF
        fatal: fetch-pack: invalid index-pack output
- **[TEILWEISE: Ursachen gefunden und behoben, Wirkung in Produktion ungeprüft]** - Beim Importieren von neuen Fotos startet die Applikation zäh und bricht immer wieder ab, bis einige viewer gestartet sind. Dann läuft es gut.
  - Gefunden: (1) Der Autoadd-Index (Foto zu Album) wurde wie die Albumliste alle 5 Minuten blockierend neu gelesen, pro Pod. Wer in dem Fenster hochlud, wartete auf den Scan. (2) Ein Foto ohne passendes Album bekam HTTP 200 mit leerem Body, der Client warf einen TypeError und der ganze Import brach ab. (3) Nichts macht den Autoadd-Index nach einer Änderung ungültig, jeder der 3 bis 5 Pods sieht sie erst nach bis zu 5 Minuten. Das erklärt auch, warum das Setzen von autoadd unzuverlässig wirkt, und mein Cache-Umbau (alte Liste weiter liefern) hätte das für den Index verschlimmert.
  - Geändert: Ein Foto ohne Album liest den Index einmal neu (frühestens 15 s nach dem letzten Lesen, mit frischem Master-Branch). Der Server antwortet mit einem Ergebnis ohne Album, der Client zeigt „Dateien ohne Album“ an und lädt die übrigen weiter. Coordinator-Scheduler-Blockade ist behoben (70e6c58).
  - Offen: Der Autoadd-Index bleibt pro Pod bis zu 5 Minuten alt, wenn kein Foto ohne Album nachfragt (siehe `docs/ereignisse-zwischen-pods.md`, Punkt 2: Messaging würde das lösen). Das Hochskalieren bei einem einzelnen, ausgelasteten Pod (HPA 20 % von 250 m CPU) ist nicht angefasst.
# Frontend-Probleme
- **[ERLEDIGT 0073f45, im Browser getestet]** - Wenn der raoa-server nicht erreichbar ist, wird nur der google-login button angezeigt, aber er funktioniert nicht.
- **[ERLEDIGT, im Browser getestet]** - Beim Anlegen von neuen alben für den Import wird das autoadd-date normalerweise nicht übernommen. Man muss später nochmals editieren
- **[ERLEDIGT, im Browser getestet]** - Das Autocommit-Feature beim importieren von Fotos funktioniert nur wenn man einen import abgebrochen hat und anschliessend fortsetzt
- **[TEILWEISE: Ursache im Code gefunden und behoben, im Browser nicht getestet]** - Umschaltung zwischen Foto-Album und Einzelfoto funktioniert manchmal nicht korrekt. Man muss im Album weit scrollen um die korrekte position zu finden
  - Gefunden: Die Einzelansicht meldete der Albumseite nie, welches Foto zuletzt zu sehen war. Die Albumseite blieb an der Position, an der sie geöffnet wurde, auch wenn man in der Einzelansicht hunderte Fotos weitergeblättert hatte (beobachtet bei grossen Alben, einmal mit Zeitfilter 1 Foto pro Minute). Dazu gab der Scroll-Timer nach 100 ms auf, wenn die Zeile noch nicht gerendert war.
  - Geändert: `LastViewedService` merkt sich das zuletzt gezeigte Foto, die Albumseite scrollt beim Wiedereintritt dorthin (`ionViewWillEnter`) und sucht die Zeile bis zu 3 s lang. Ein fehlender `timestamp`-Parameter (`null`) löst kein Refresh mehr aus.
  - Offen: Nicht im Browser getestet (die lokale Umgebung mit einem grossen, verarbeiteten Album war nicht aufgebaut, `ng test` ist im Projekt nicht eingerichtet). Der Angular-Client wird gerade nach Rust/Yew portiert, das Verhalten muss dort ebenfalls umgesetzt werden.
- **[NICHT REPRODUZIERT – offen]** - Filter-Optionen werden von der Album-Ansicht nicht korrekt an die Einzelansicht übergeben. Beim weiterblättern werden die Filter nicht angewendet
- **[ERLEDIGT: Streaming über signierte Links, Range-Requests getestet]** - Videos werden immer komplett heruntergeladen, statt gestreamt. Das lässt die Applikation sehr langsam erscheinen.
- **[TEILWEISE: Meldungen und kein leerer Cache erledigt; automatische Token-Erneuerung (silent refresh) OFFEN]** - Wenn das JWT-Token abläuft, funktionieren einige Operationen im UI nicht mehr korrekt. Teilweise werden sogar leere Medien in den Cache geladen. Das sollte für den Anwender besser kommuniziert werden (und keine Medien heruntergeladen werden)
# Strukturelle Probleme
- **[OFFEN]** - Login nur mit Google-Login. Gut für die Leute die sowieso eines haben, schlecht für Leute ausserhalb dieses Ökosystems. (Weil ich selber kein Login bei einem anderen grossen System habe, kann ich kein Apple- oder Meta-Login erstellen)
# Performance Probleme
Konzept: Elasticsearch-DB und Cache auf SSD, Original-Medien auf HDD
- **[TEILWEISE ERLEDIGT: auf der Dev-Umgebung (Ryzen 9 7900X3D, VAAPI) getestet und funktionsfähig, Produktion noch nicht umgestellt]** - HW-Beschleunigung bei Video-Skalierung funktioniert meistens nicht
  - Einstellung: `videoEncoder.mode: vaapi` im Chart (Standard `legacy` = unverändert). Ergebnisse stehen mit `logFile: /cache/hwenc.log` in einer Datei, weil die Job-Pods gelöscht werden.
  - Messung (7:25 min, 1080p60, 1,39 GB): Hybridkette (CPU dekodiert und skaliert, GPU encodiert) 68 s / 94 s / 131 s für 800 / 1600 / 1080p, zusammen rund 1,5-fache Echtzeit. Software braucht für ein 10-min-Video über eine Stunde.
  - Die volle GPU-Kette (`vaapiFullHardware`) ist schneller, hängt aber auf dieser AMD-iGPU ab 1280×720. Dekodieren auf der GPU (`vaapiHwDecode`) ist rund 30-40 % langsamer und bleibt aus.
  - Die 100-Pixel-Video-Vorschau entfällt (der Client spielt Videos nur ab 800 Pixeln).
  - Offen: Alle Stufen in einem ffmpeg-Aufruf, damit die Quelle nur einmal dekodiert wird (die CPU-Dekodierung ist der grösste Zeitposten). Zielbitrate prüfen (4000 kbit/s je Megapixel, 1080p-Vorschau 479 MB bei 1,39 GB Quelle). Intel/NVIDIA nicht getestet.
- **[OFFEN]** - git clone von grossen Alben ist sehr langsam
- **[TEILWEISE: Analyse im Poller <10 ms/Album gemessen, Wirkung in Produktion ungeprüft]** - Analyse der fehlenden Bilder/Videos bei grossen Alben (um den Media-Processor zu starten) ist extrem langsam
- **[OFFEN – Messung in Produktion nötig]** - Download von Original-Dateien (Foto oder Video) ist oft so langsam, dass der Client ein Timeout bringt. Beim 2. Versuch klappt es dann oft
- **[OFFEN]** - Der Coordinator hat keinen Timeout für Media-Processor-Jobs. Fällt ein Node mitten im Job aus, wartet er auf den verlorenen Job, und das Album bleibt hängen, bis der Coordinator neu gestartet wird (Dev-Umgebung, Dezember 2026).
- **[OFFEN, Hardware]** - Der Dev-Node (Ryzen 9 7900X3D) hat unter Dauerlast durch den Media-Processor thermisch abgeschaltet (`internal CPU thermal limit was tripped`). Kühlung und CPU-Limit des Jobs (`processorResources.limits.cpu`) prüfen.
# fehlende features
- **[OFFEN]** - Nutzer können Fotos nur einzeln downloaden. Downloads von ganzen listen oder gar ganzen alben wurden gewünscht
- **[OFFEN]** - es gibt eine "mobile" instanz: photos.lkw.teamkoenig.ch und eine öffentliche instanz: photos.teamkoenig.ch. Die Synchronisation läuft im Moment über Cron-Jobs und Shellskripts. Diese sind wartungsintensiv und wenn während der Synchronisation weitere Fotos hinzukommen bricht es ab. photos.lkw.teamkoenig.ch läuft ausserdem über mobilfunk. D.h. es ist langsam und im Ausland ist der Traffic auch ziemlich limitiert. Bessere Synchroniation würde helfen