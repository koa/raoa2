# Up- und Downscaling probleme beim viewer
- **[OFFEN – Ursache vermutlich Ingress/Proxy, Messung in Produktion nötig]** - Der git-download bricht manchmal mitten drin ab

        Cloning into bare repository 'Frauenfeld 2026.git'...
        remote: Counting objects: 15669, done
        remote: Finding sources: 100% (15669/15669)
        error: RPC failed; curl 92 HTTP/2 stream 7 was not closed cleanly: INTERNAL_ERROR (err 2)
        fatal: early EOF
        fatal: fetch-pack: invalid index-pack output
- **[OFFEN – Messung in Produktion nötig; Coordinator-Scheduler-Blockade behoben (70e6c58), Wirkung ungeprüft]** - Beim Importieren von neuen Fotos startet die Applikation zäh und bricht immer wieder ab, bis einige viewer gestartet sind. Dann läuft es gut.
# Frontend-Probleme
- **[ERLEDIGT 0073f45, im Browser getestet]** - Wenn der raoa-server nicht erreichbar ist, wird nur der google-login button angezeigt, aber er funktioniert nicht.
- **[ERLEDIGT, im Browser getestet]** - Beim Anlegen von neuen alben für den Import wird das autoadd-date normalerweise nicht übernommen. Man muss später nochmals editieren
- **[ERLEDIGT, im Browser getestet]** - Das Autocommit-Feature beim importieren von Fotos funktioniert nur wenn man einen import abgebrochen hat und anschliessend fortsetzt
- **[NICHT REPRODUZIERT – offen]** - Umschaltung zwischen Foto-Album und Einzelfoto funktioniert manchmal nicht korrekt. Man muss im Album weit scrollen um die korrekte position zu finden
- **[NICHT REPRODUZIERT – offen]** - Filter-Optionen werden von der Album-Ansicht nicht korrekt an die Einzelansicht übergeben. Beim weiterblättern werden die Filter nicht angewendet
- **[ERLEDIGT: Streaming über signierte Links, Range-Requests getestet]** - Videos werden immer komplett heruntergeladen, statt gestreamt. Das lässt die Applikation sehr langsam erscheinen.
- **[TEILWEISE: Meldungen und kein leerer Cache erledigt; automatische Token-Erneuerung (silent refresh) OFFEN]** - Wenn das JWT-Token abläuft, funktionieren einige Operationen im UI nicht mehr korrekt. Teilweise werden sogar leere Medien in den Cache geladen. Das sollte für den Anwender besser kommuniziert werden (und keine Medien heruntergeladen werden)
# Strukturelle Probleme
- **[OFFEN]** - Login nur mit Google-Login. Gut für die Leute die sowieso eines haben, schlecht für Leute ausserhalb dieses Ökosystems. (Weil ich selber kein Login bei einem anderen grossen System habe, kann ich kein Apple- oder Meta-Login erstellen)
# Performance Probleme
Konzept: Elasticsearch-DB und Cache auf SSD, Original-Medien auf HDD
- **[IN ARBEIT: experimenteller Code mit `[hwenc]`-Logs, Standard `legacy` = unverändert; Testlauf auf Dev-Umgebung nötig]** - HW-Beschleunigung bei Video-Skalierung funktioniert meistens nicht
- **[OFFEN]** - git clone von grossen Alben ist sehr langsam
- **[TEILWEISE: Analyse im Poller <10 ms/Album gemessen, Wirkung in Produktion ungeprüft]** - Analyse der fehlenden Bilder/Videos bei grossen Alben (um den Media-Processor zu starten) ist extrem langsam
- **[OFFEN – Messung in Produktion nötig]** - Download von Original-Dateien (Foto oder Video) ist oft so langsam, dass der Client ein Timeout bringt. Beim 2. Versuch klappt es dann oft
# fehlende features
- **[OFFEN]** - Nutzer können Fotos nur einzeln downloaden. Downloads von ganzen listen oder gar ganzen alben wurden gewünscht
- **[OFFEN]** - es gibt eine "mobile" instanz: photos.lkw.teamkoenig.ch und eine öffentliche instanz: photos.teamkoenig.ch. Die Synchronisation läuft im Moment über Cron-Jobs und Shellskripts. Diese sind wartungsintensiv und wenn während der Synchronisation weitere Fotos hinzukommen bricht es ab. photos.lkw.teamkoenig.ch läuft ausserdem über mobilfunk. D.h. es ist langsam und im Ausland ist der Traffic auch ziemlich limitiert. Bessere Synchroniation würde helfen