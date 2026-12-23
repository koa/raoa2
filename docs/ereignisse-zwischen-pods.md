# Ereignisse zwischen den Pods

Zweck: Alle Fälle, in denen ein Pod etwas weiss, das ein anderer Pod erfahren muss, und heute **nur durch Polling oder
Cache-Ablauf** erfährt. Die Liste soll einer späteren Lösung mit Messaging (zum Beispiel NATS, Redis Pub/Sub oder
Kafka) als Anforderung dienen. Es ist nichts davon umgesetzt.

Stand: Dezember 2026, gelesen im Code (Tag `[Code]`). Nichts davon ist in der Produktion gemessen, die Zeiten sind die
im Code eingestellten Werte. Die Pods: **Viewer** (1 bis 5, HPA), **Coordinator** (genau 1), **Media-Processor-Jobs**
(Kubernetes-Jobs, vom Coordinator gestartet). Gemeinsam sind nur Elasticsearch (ES) und drei Volumes (Repositories,
Cache, Import).

## Übersicht

| # | Ereignis | Erzeuger | Empfänger | Heute | Verzögerung |
|---|----------|----------|-----------|-------|-------------|
| 1 | Neues Album (Verzeichnis) | Viewer (`createAlbum`), Git-Clone von aussen | alle Viewer, Coordinator | Verzeichnisvergleich | 5 s, sonst 5 min |
| 2 | Autoadd eines Albums geändert | Viewer (`updateAlbum`, `createAlbum`) | alle Viewer | Cache-Ablauf | bis 5 min |
| 3 | Neuer Stand eines Albums (Commit, Push) | Viewer, Git-Push, Coordinator | Coordinator, alle Viewer | Polling, Cache-Ablauf | 7 s (Coordinator), 20 s (Viewer) |
| 4 | Album verarbeitet (ES aktualisiert) | Coordinator | Browser über Viewer | Polling der Subscription | 30 s |
| 5 | Commit-Auftrag und sein Fortschritt | Viewer (`enqueueCommit`) | Coordinator, danach Browser | Polling | 7 s, Browser nach Takt |
| 6 | Benutzer, Gruppe oder Rechte geändert | Viewer (Mutationen) | Coordinator (ES-Kopie), alle Viewer | Polling, Cache-Ablauf | 5 s plus 10 s |
| 7 | Dateien des Media-Processors fertig | Job-Pod | Coordinator | Kubernetes-Watch, Verzeichnis-Cache | Cache wird nie ungültig |
| 8 | Konfiguration geändert | Kubernetes (ConfigMap) | Coordinator, Viewer | Reload des Spring-Cloud-Kubernetes | nur Coordinator reagiert |

## Die Ereignisse im Einzelnen

### 1. Neues Album
- **Wo**: `BareAlbumList` (raoa-libs), Liste `repositories`. Das Album entsteht als Verzeichnis `*.git` auf dem
  Repository-Volume, durch `createAlbum` im Viewer oder von aussen (Clone, Sync-Skript).
- **Heute** [Code]: Jeder Pod hat seine eigene Liste. Bei jedem Zugriff vergleicht ein Pod höchstens alle 5 s (`DIRECTORY_CHECK_INTERVAL`)
  die Verzeichnisnamen mit dem letzten Scan und öffnet nur neue Verzeichnisse. Ein voller Scan läuft alle 5 Minuten
  (`MAX_REPOSITORY_CACHE_TIME`, bei 545 Alben 20 bis 30 s auf der HDD). Der erzeugende Pod ruft `resetCache()` und
  sieht das Album sofort.
- **Folge**: Ohne den Verzeichnisvergleich sah der Coordinator neue Alben erst nach bis zu 5 Minuten.
- **Mit Messaging**: Ereignis `album-created {albumId, path}`. Der Verzeichnisvergleich bleibt als Sicherheitsnetz
  (zum Beispiel für Clones von aussen, die kein Ereignis auslösen).

### 2. Autoadd eines Albums geändert
- **Wo**: `BareAlbumList.autoaddIndex` (Zuordnung Zeitpunkt zu Album für den Upload, `detectTargetAlbum`). `.autoadd`
  wird von `Mutation.updateAlbum` und `createAlbum` geschrieben (`updateAutoadd`).
- **Heute** [Code]: Nichts macht den Index ungültig. Jeder Pod liest ihn höchstens alle 5 Minuten neu
  (`MAX_AUTOINDEX_CACHE_TIME`), und nach dem Ablauf liefert er zuerst noch die **alte** Liste (stale-while-revalidate).
- **Folge**: Ein Upload, der auf einen anderen Pod als die Änderung trifft, findet kein Album (HTTP 200 mit leerem
  Body, Fehler im Client). Das ist die Ursache für „autoadd setzen läuft unzuverlässig“. Bei 3 bis 5 Pods entscheidet
  der Zufall.
- **Gemildert** [Code]: Findet ein Foto kein Album und ist der Index älter als 15 s, liest der Pod ihn einmal neu
  (`BareAlbumList.albumOf`, wartet höchstens 30 s) und verwirft dafür den 20-s-Cache des Master-Branches aller Alben
  (`GitAccess.forgetCachedState`, ohne das sähe er die Änderung erst nach bis zu 20 s, siehe 3). Fotos ohne Album
  lösen so höchstens alle 15 s einen Scan aus. Der Server antwortet für solche Dateien mit einem Ergebnis ohne Album
  und der Client zeigt sie als „Dateien ohne Album“ an.
- **Mit Messaging**: Ereignis `autoadd-changed {albumId}`. Jeder Viewer liest nur dieses Album neu und führt es in den
  Index nach.

### 3. Neuer Stand eines Albums
- **Wo**: Das Repository bekommt einen neuen Commit: Import-Commit (`commitAll`), Metadaten (`updateMetadata`,
  Schlüsselwörter über `mutate`), Push über den Git-Server des Viewers, `BareGitAccess.getMetadata` legt Metadaten an.
- **Heute** [Code], zwei getrennte Empfänger:
  - Der **Coordinator** fragt alle 7 s (`Poller.poll`) für jedes Album die aktuelle Version ab und vergleicht sie mit
    `AlbumData.currentVersion` in ES. Bei Abweichung startet er die Verarbeitung.
  - Die **Viewer** cachen Master-Ref und Baum eines Albums 20 s (`BareGitAccess.REPOSITORY_CACHE_TIME`). Ein anderer Pod
    sieht eine neue Datei also erst nach bis zu 20 s.
- **Mit Messaging**: Ereignis `album-changed {albumId, newVersion}`. Der Coordinator verarbeitet das Album sofort
  (der 7-s-Takt bleibt als Sicherheitsnetz), die Viewer verwerfen den Cache dieses Albums.

### 4. Album verarbeitet
- **Wo**: Der Coordinator schreibt `AlbumData` und `AlbumEntryData` in ES. Die Viewer lesen ES direkt, ohne eigenen Cache
  für Alben (Ausnahme: Benutzer und Gruppen, siehe 6).
- **Heute** [Code]: Für den Browser gibt es die GraphQL-Subscription `albumModified` (`Subscription.java`). Sie fragt pro
  Abonnent alle 30 s alle Alben ab (`listAlbums`, bei 545 Alben) und prüft pro Album die Rechte. Fehler beenden den Strom.
- **Folge**: Ein Browser sieht neue oder veränderte Alben bis zu 30 s später. Die Last wächst mit der Zahl der
  Abonnenten mal der Zahl der Alben.
- **Mit Messaging**: Ereignis `album-updated {albumId, version}` vom Coordinator. Jeder Viewer reicht es an seine
  Abonnenten weiter, wenn deren Rechte passen. Das Polling entfällt.

### 5. Commit-Auftrag und sein Fortschritt
- **Wo**: `enqueueCommit` im Viewer speichert einen `CommitJob` in ES (Phase `READY`). Der Coordinator führt ihn aus
  (`READY`, `ADD_FILES`, `WRITE_TREE`, `DONE` oder `FAILED`).
- **Heute** [Code]: Der Coordinator fragt alle 7 s (`runCommits`) nach Aufträgen in `READY`. Beim Fehler oder Neustart
  setzt `resetJobStates` Aufträge aus `ADD_FILES`/`WRITE_TREE` auf `READY` zurück. Fertige und fehlgeschlagene Aufträge
  löscht er nach 1 Tag (stündlich). Der Browser fragt den Fortschritt über `pollCommitState` ab (Takt in
  `import.page.ts`).
- **Mit Messaging**: Ereignis `commit-enqueued {jobId}` an den Coordinator. Fortschrittsereignisse
  `commit-progress {jobId, phase, step, total}` an den Viewer, der den Browser bedient. Der Auftrag bleibt in ES,
  damit er einen Neustart überlebt.

### 6. Benutzer, Gruppen und Rechte
- **Wo**: Die Wahrheit liegt als Dateien im Git (`GitUserManager`). Der Viewer schreibt dort (zum Beispiel `updateUser`,
  `setAlbumVisibility`, `createTemporaryPassword`). Eine Kopie in ES dient den Abfragen.
- **Heute** [Code]:
  - Die ES-Kopie von Benutzern und Gruppen füllt der Coordinator alle 5 s (`Poller.updateUsers` ruft `updateUserData`).
  - Jeder Viewer cacht gelesene Benutzer (LRU 20) und Gruppen (LRU 200) je 10 s (`ElasticSearchDataViewService.CACHE_TIME`).
  - Der Admin-Benutzer wird alle 60 s geprüft und angelegt (`InitAdminUserIfMissing`).
- **Folge**: Ein Rechteentzug wirkt je nach Pod nach etwa 5 bis 15 s. Der Cache pro Pod ist nicht abstimmbar. Ein
  Benutzer ist so nicht sofort gesperrt.
- **Mit Messaging**: Ereignis `user-changed {userId}` und `group-changed {groupId}`. Der Coordinator schreibt die
  ES-Kopie nur noch auf dieses Ereignis, die Viewer verwerfen den Cache-Eintrag.

### 7. Dateien des Media-Processors fertig
- **Wo**: Der Coordinator startet Jobs (`KubernetesMediaProcessor`) und erhält deren Ende per Kubernetes-Watch
  (fabric8 `Watcher`), das ist kein Polling. Die Ergebnisse (Vorschauen) liegen auf dem Cache-Volume.
- **Heute** [Code]: Der Coordinator hält eine Liste der vorhandenen Dateien je Verzeichnis (`Poller.existingFilesCache`,
  LRU mit 50 Verzeichnissen). Sie wird nicht ungültig gemacht, nur verdrängt.
- **Folge**: Dateien, die nach dem Laden der Liste entstehen, gelten bis zur Verdrängung als fehlend (hier ist der
  Zusammenhang noch nicht gemessen, nur im Code gelesen).
- **Mit Messaging**: Ein Ereignis `files-created {albumId, files}` des Jobs würde den Cache-Eintrag ersetzen. Der
  Kubernetes-Watch bleibt für das Ende des Jobs.

### 8. Konfigurationsänderung
- **Heute** [Code]: Der Coordinator hat `reload.enabled=true` mit `strategy=shutdown`: er beendet sich, wenn sich die
  ConfigMap ändert, Kubernetes startet ihn neu. Der Viewer hat `strategy=refresh`, aber das Reload ist nicht aktiviert.
  Die Media-Processor-Jobs lesen die ConfigMap nur beim Start.
- **Mit Messaging**: Hier nicht nötig, das macht Kubernetes. Aufgeführt, weil es das einzige Ereignis ist, das heute
  ohne Polling auskommt.

## Kein Ereignis nötig (gemeinsamer Speicher)
- **Uploads** [Code]: Ein Viewer-Pod schreibt die Datei auf das gemeinsame Import-Volume und einen `UploadedFile` in
  ES. Der Commit läuft später in einem anderen Pod und liest dort. Jeder Pod räumt alle 10 Minuten Uploads auf, die
  älter als 24 Stunden sind (`cleanupOldUploads`). Das ist nicht koordiniert, aber wirkt nur auf das gemeinsame
  Volume.
- **Anmeldung** [Code]: Benutzer, temporäre Passwörter und Zugriffsanfragen liest der Viewer bei jeder Anfrage aus ES
  (`findUserForAuthentication`, ohne Cache).
- **Signierte Medienlinks** [Code]: Alle Pods nutzen dasselbe Geheimnis (`raoa.viewer.media-url-secret`).

## Anforderungen an eine Lösung
- **Verlust von Ereignissen darf nichts zerstören.** Ein Pod, der gerade startet oder kurz keine Verbindung hat, muss
  den aktuellen Stand wiederfinden. Darum bleibt jedes heutige Polling mit langem Intervall als Sicherheitsnetz (Verzeichnisvergleich,
  Versionsvergleich, voller Scan). Das Ereignis macht es schnell, das Polling macht es sicher.
- **Ereignisse sind Hinweise, keine Daten.** Sie enthalten eine ID und höchstens eine Version. Der Empfänger liest den
  Stand selbst aus Git oder ES. So müssen sie weder geordnet noch genau einmal zugestellt werden, gleiche
  Ereignisse dürfen mehrfach ankommen (idempotent).
- **Ein Pod muss sein eigenes Ereignis nicht nochmal verarbeiten**, wenn er den Cache schon selbst aufgefrischt hat
  (heute zum Beispiel `resetCache()`), das spart doppelte Scans.
- **Fan-out ist unterschiedlich.** 1, 2, 3 (Viewer-Teil) und 6 gehen an alle Viewer, 3 (Coordinator-Teil) und 5 an
  genau den Coordinator, 4 an den Viewer, der den Abonnenten hält.
- **Lastwirkung**: Der volle Scan von 545 Alben dauert 20 bis 30 s und läuft in jedem Viewer. Ein Ereignis für ein
  einzelnes Album (1, 2, 3) ersetzt diesen Scan durch das Lesen eines Albums.
- **Messen**: Die bestehenden Metriken (`raoa_album_scan_*`) zeigen, ob das Nachziehen funktioniert. Für die Ereignisse
  wären nützlich: Alter der Albumliste je Pod, Alter des Autoadd-Index je Pod und die Zeit zwischen Ereignis und
  Sichtbarkeit im anderen Pod.

## Weitere Abfragen im Viewer (kein Ereignis, nur Hinweis)
- Externe Daten der Alben (Timescoring-Resultate, FNCH-Teilnehmer, `AbstractStoredResults`): nur der Koordinator fragt die Quellen
  (`AlbumResultsPoller`, alle 2 Minuten ein Durchlauf, je Quelle nach eigenem Zeitplan; `lastCheck` je Prozess). Der Viewer liest nur
  die gespeicherte Datei; ein Administrator kann ein Album sofort abrufen (`refreshAlbumResults`, der Viewer fragt dann selbst). Das
  Ergebnis steht danach als Commit im Album; andere Pods sehen es über die Albumversion.

## Nicht in dieser Liste
- Browser-Caches (Service Worker, `DataService` im Client) sind kein Pod-zu-Pod-Ereignis. Sie hängen aber am
  Ereignis 4: Solange der Viewer das Ereignis nicht kennt, kennt es der Browser nicht.
- Code-Review-Funde zu denselben Stellen (zum Beispiel Lost Updates in `GitUserManager`, Thread-Pool-Engpässe)
  stehen im Review-Bericht und nicht hier.
