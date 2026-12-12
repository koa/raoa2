# Up- und Downscaling probleme beim viewer
- Der git-download bricht manchmal mitten drin ab

        Cloning into bare repository 'Frauenfeld 2026.git'...
        remote: Counting objects: 15669, done
        remote: Finding sources: 100% (15669/15669)
        error: RPC failed; curl 92 HTTP/2 stream 7 was not closed cleanly: INTERNAL_ERROR (err 2)
        fatal: early EOF
        fatal: fetch-pack: invalid index-pack output
- Beim Importieren von neuen Fotos startet die Applikation zäh und bricht immer wieder ab, bis einige viewer gestartet sind. Dann läuft es gut.
# Frontend-Probleme
- Wenn der raoa-server nicht erreichbar ist, wird nur der google-login button angezeigt, aber er funktioniert nicht.
- Beim Anlegen von neuen alben für den Import wird das autoadd-date normalerweise nicht übernommen. Man muss später nochmals editieren
- Das Autocommit-Feature beim importieren von Fotos funktioniert nur wenn man einen import abgebrochen hat und anschliessend fortsetzt
- Umschaltung zwischen Foto-Album und Einzelfoto funktioniert manchmal nicht korrekt. Man muss im Album weit scrollen um die korrekte position zu finden
- Filter-Optionen werden von der Album-Ansicht nicht korrekt an die Einzelansicht übergeben. Beim weiterblättern werden die Filter nicht angewendet
- Videos werden immer komplett heruntergeladen, statt gestreamt. Das lässt die Applikation sehr langsam erscheinen.
- Wenn das JWT-Token abläuft, funktionieren einige Operationen im UI nicht mehr korrekt. Teilweise werden sogar leere Medien in den Cache geladen. Das sollte für den Anwender besser kommuniziert werden (und keine Medien heruntergeladen werden)
# Strukturelle Probleme
- Login nur mit Google-Login. Gut für die Leute die sowieso eines haben, schlecht für Leute ausserhalb dieses Ökosystems. (Weil ich selber kein Login bei einem anderen grossen System habe, kann ich kein Apple- oder Meta-Login erstellen)
# Performance Probleme
Konzept: Elasticsearch-DB und Cache auf SSD, Original-Medien auf HDD
- HW-Beschleunigung bei Video-Skalierung funktioniert meistens nicht
- git clone von grossen Alben ist sehr langsam
- Analyse der fehlenden Bilder/Videos bei grossen Alben (um den Media-Processor zu starten) ist extrem langsam
- Download von Original-Dateien (Foto oder Video) ist oft so langsam, dass der Client ein Timeout bringt. Beim 2. Versuch klappt es dann oft
# fehlende features
- Nutzer können Fotos nur einzeln downloaden. Downloads von ganzen listen oder gar ganzen alben wurden gewünscht
- es gibt eine "mobile" instanz: photos.lkw.teamkoenig.ch und eine öffentliche instanz: photos.teamkoenig.ch. Die Synchronisation läuft im Moment über Cron-Jobs und Shellskripts. Diese sind wartungsintensiv und wenn während der Synchronisation weitere Fotos hinzukommen bricht es ab. photos.lkw.teamkoenig.ch läuft ausserdem über mobilfunk. D.h. es ist langsam und im Ausland ist der Traffic auch ziemlich limitiert. Bessere Synchroniation würde helfen