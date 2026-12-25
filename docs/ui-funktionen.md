# UI-Funktionsinventar (Angular-Client)

Ziel: Liste dessen, was ein Ersatz oder ein umgebauter Server liefern muss. Stand: Lesen des Codes in
`raoa-viewer-client/src/app` (Angular 15, Ionic, Service Worker). Nichts davon wurde im Browser ausgeführt.
Der Stand des Rust/Yew-Clients steht in §6. Quellen: Templates (`*.html`), Services, `*.graphql`.

## 1. Seiten und Navigation

| Route | Seite | Wer | Funktion |
|---|---|---|---|
| `/` | leitet auf `/album` | alle | |
| `/login` | Login | alle | „Sign in with Google“ (OIDC Code Flow, `accounts.google.com`, Scopes `openid profile email`) |
| `/welcome` | Übersicht | angemeldet | Konto, Zugang beantragen, Tokens, lokale Daten, Admin-Kacheln |
| `/album` | Albumliste | registriert | Suche, Karten pro Album |
| `/album/:id` | Album | registriert | Foto-Raster, Filter, Selektion, Tags, Diashow |
| `/album/:id/…` (Medium) | Einzelansicht | registriert | Bild/Video, Metadaten, Download, Teilen, Stichworte |
| `/album/:id/manage` | Album verwalten | Admin | Auto-Add, FNCH-ID, Nutzer, Gruppen |
| `/import` | Fotos hochladen | Editor/Admin | Upload, Commit, Album erstellen |
| `/manage-users`, `/manage-users/user/:id` | Nutzer | Admin | Liste, Details, Gruppen, Alben |
| `/manage-teams`, `/manage-teams/:id` | Gruppen | Admin | Liste, Details, Nutzer, Alben |
| `/process-pending-requests` | Anträge | Admin | Zugangsanträge annehmen oder ablehnen |
| `/sync` | Synchronisieren | Admin | erzeugt ein Shell-Skript mit `git clone/fetch` aller Alben; listet die temporären Passwörter und widerruft sie |
| `/presentation` | Präsentationsfenster | registriert | zweites Fenster für Diashow |
| `/svps/competition/:id`, `…/day/:d`, `…/startlist/:id` | FNCH-Daten | registriert | Startlisten und Ergebnisse (Swiss Equestrian) |

Alle Guards lassen offline (`navigator.onLine === false`) alles durch. Menü: Alben, Übersicht, Import (Editor),
Benutzer und Gruppen verwalten (Admin). Rollen laut `UserPermissions`: `isRegistered`, `canEdit`,
`canManageUsers`.

## 2. Funktionen im Detail

### 2.1 Anmeldung und Zugang
- Google-Login im Browser, JWT als `Authorization: Bearer` an `/graphql` und `/rest/**` (Interceptor).
- Neuer Nutzer: Teamname eingeben, „Zugang beantragen“ (`requestAccess`). Status: `AUTHENTICATED`,
  `AUTHORIZATION_REQUESTED`, `AUTHORIZED`. Anträge landen beim Admin.
- Admin nimmt an (`createUser`) oder lehnt ab (`removeRequest`). Hinweis „N neue User“ auf der Übersicht.
- Temporäre Passwörter („Token“): anlegen (1 Tag bis 1 Jahr, Passwort in Zwischenablage), auflisten, löschen.
  Sie sind die Anmeldung für `git` (Basic-Auth, Benutzer = Nutzer-ID).
- Sentry bekommt Name und E-Mail des angemeldeten Nutzers.

### 2.2 Albumliste
- Suche (500 ms Debounce), Karten mit Datum, Titel, Anzahl Medien, bei Admin FNCH-ID und Einstellungs-Knopf.
- Pro Album Offline-Schalter (aus, lädt, bereit, unvollständig). Vorher wird der freie Speicher geprüft; reicht er nicht, bleibt das Album nicht markiert und die Liste warnt.
- Albumliste und Versionen kommen aus `listAlbums`; Änderungen kommen live per Subscription `albumModified`.

### 2.3 Albumansicht (der kritische Teil)
- **Der Client lädt die gesamte Eintragsliste eines Albums auf einmal** (`albumById { entries {…} }` mit Name,
  Grösse, Zeit, Typ, Stichworten, Kamera, Belichtung u. a.) und speichert sie in IndexedDB. Filter, Zählungen,
  Sortierung und Layout rechnet der Client selbst. Bei 15 000 Einträgen ist das die Last dieser Seite. [Code]
- Raster: „Justified Layout“, Zeilen gruppiert in Blöcke, Tagesüberschriften; Bilder erst bei Sichtbarkeit
  (`appInViewport`) über `getImage(maxLength)`; Zeilenhöhe aus `targetWidth/targetHeight`.
- Vorschaugrösse: Stufen 100, 800, 1600, 3200 (`findNextStep`: bis 400 px gilt 100, bis 800 px 800, bis 1600 px 1600,
  darüber 3200). Der Cache wird auch nach grösseren Stufen durchsucht (online bis 3 Stufen, offline bis 10).
- Filter (Seitenmenü rechts, Zustand in URL-Query): Medientyp (alle/Fotos/Videos), Tag (UND-Kombination),
  Tag-Zähler, Datum (Einzeltag mit Zähler), „Anzahl Fotos reduzieren“ (je Sekunde, Minute, 10 Minuten oder keine).
- Auswahlmodus (Menü „Auswählen“, Strg-Klick), Bereichsauswahl mit Shift, Mehrfachauswahl.
- Stichworte (Editor): auf Auswahl hinzufügen oder entfernen, neues Tag per Eingabe, Änderungen werden **lokal
  gesammelt** und erst mit „Speichern“ als `mutate` gesendet („Abbrechen“ verwirft). Zähler ausstehender Änderungen.
  Offline möglich. Tags mit `@` werden als Person dargestellt.
- Diashow: Auswahl zur Diashow hinzufügen oder entfernen (nur sichtbar, wenn ein zweites Fenster offen ist,
  `ngx-multi-window`). Die Diashow-Liste liegt lokal in IndexedDB.
- Pinch-Zoom mit zwei Fingern ändert die Zeilenbreite des Rasters (`maxWidth`, Layout wird neu berechnet), die
  Scroll-Position bleibt über den Zeitstempel erhalten, Titel und letzte Aktualisierung stehen in der Kopfzeile.
- Kopfzeile: „Auswählen“ (Schalter, Funktionen der Auswahl erscheinen darunter), Filter, Grösse, Album herunterladen und das Menü „Wettkampf“ (Startlisten und Rangliste von Swiss Equestrian, Ergebnisse von Timescoring; nur wenn der Album eine Veranstaltung hat).
- Sync-Knopf pro Album (Offline-Verfügbarkeit).
- Download der Originale (Verzeichnis, ZIP, `git clone`) siehe CLAUDE.md; der alte Endpunkt `album-zip` ist entfernt.

### 2.4 Einzelansicht
- Swiper mit Vorgänger, aktuellem und nächstem Medium, Zoom, Pfeile und Tastatur (links/rechts), Zurück.
- Video: Abspielen über `videoStreamUri` (signierter Link, MP4-Stufen; neuer Client: Standbild mit „Abspielen“), sonst Standbild.
- Metadaten: Dateiname, Zeit, Kamera, Belichtung, Blende, Brennweite, ISO, Stichworte; Editor kann Stichworte
  entfernen und hinzufügen (mit Autovervollständigung aus bekannten Tags des Albums, sofort per
  `updateAlbumEntry`).
- Download: Foto im Original (`/rest/album/{a}/{e}/original`), Video nur als Transkodierung (hohe Qualität = 1600,
  niedrige = 800). Teilen per `navigator.share` mit Datei (Foto im Original, Video in 1600/800).
- Aufnahme in die Diashow, Präsentation an das zweite Fenster senden (`showMedia`-Nachricht).

### 2.5 Präsentationsfenster
- Zweites Browserfenster, zeigt zufällig Einträge der lokalen Diashow-Liste (alle 5 s), oder das per Nachricht
  gewählte Medium. Bildgrösse = grösste Bildschirmseite (Stufen bis 3200). Nur Bilder, keine Videos.

### 2.6 Offline und Cache
- Service Worker (Angular, `ngsw-config.json`): App und Assets werden vorab geladen, kein Daten-Caching dort.
- Eigene Caches: Bilder und Videos in der Cache API, Alben, Einträge, Tags, Berechtigungen, Gerätedaten,
  Upload-Liste und Diashow in IndexedDB (`StorageService`).
- „Offline herunterladen“ (Übersicht): für Alben mit gesetztem Sync-Schalter werden je Eintrag die Stufe
  `max(Bildschirm/8, 25)` und die Bildschirmgrösse geladen (bei Videos zusätzlich MP4-Stufen), mit Fortschritt je
  Album und Eintrag, abbrechbar. Anzeige von belegtem Speicher und Quota, „Daten löschen“.
- Alle Albumansichten und Stichwortänderungen funktionieren offline mit den lokalen Daten.

### 2.7 Import (im Browser)
- „Verzeichnis wählen“ (File System Access API, `showDirectoryPicker`), rekursive Analyse. Nur Chromium.
- Upload jeder Datei einzeln per `POST /rest/import/{dateiname}` mit höchstens 3 parallelen Uploads, 3 Wiederholungen
  pro Datei, Fortschritt gesamt und je Datei. Antwort: `fileId`, `byteCount`, `suggestedAlbum` (Album nach
  Aufnahmezeit und „Auto-Add“-Zeitfenstern).
- Bereits hochgeladene Dateien werden erkannt (Name, Grösse, Änderungszeit) und beim Neustart übersprungen. Die
  Upload-Liste liegt in IndexedDB, „Uploads zurücksetzen“.
- Je Zielalbum: „N Commit“ (Mutation `enqueueCommit`), Fortschritt per Poll alle 5 s (`pollCommitState`, Phasen
  READY, ADD_FILES, WRITE_TREE, DONE), optional automatischer Commit nach dem Upload, „Löschen“ der
  committeten lokalen Einträge.
- Album erstellen: übergeordneter Ordner, Name, Datum, optional Auto-Add-Zeit (`createAlbum`, `updateAlbum`).
- Die Commit-Grösse entspricht dem, was beim Upload zusammenkommt (Anzahl Dateien je Commit nicht begrenzt).
- Neuer Client (`pages/import/`): dasselbe mit Unterschieden: der Upload geht über `XMLHttpRequest` (Fortschritt), die
  Fortschrittsanzeige zählt nur die neu zu sendenden Dateien, eine Datei mit abweichender Grösse in der Antwort gilt als
  fehlgeschlagen, ein fehlgeschlagener Commit (`FAILED`) wird gemeldet und lässt die Dateien erneut committen, und „Löschen“
  fragt vorher nach und bittet den Browser um Schreibrechte auf das Verzeichnis. Gelöscht wird eine Datei nur, wenn ihre
  Git-ID (neu von der Karte gelesen) gleich der ist, die der Server nach dem Import aus dem Album zurückgelesen und geprüft hat
  (`ImportingFile.objectId`); sonst bleibt sie auf dem Gerät und wird gemeldet. Die Upload-Liste liegt im Object Store
  `uploaded_files` der Datenbank `photos` (Version 3). Die Handles der File System Access API werden über `js_sys`
  aufgerufen (web-sys kennt sie nur als instabile API).
- Korrektur während des Imports (neuer Client): die Upload-Antwort enthält die Aufnahmezeit (`captureTime`), der Server
  behält auch Dateien ohne passendes Album (nur Dateien ohne Aufnahmezeit nicht). Der Client ordnet die noch nicht
  committeten Dateien selbst nach den Auto-Add-Zeiten der Alben zu (letzte Auto-Add-Zeit vor der Aufnahme, wie der
  Server). Die Karte „Zeitleiste“ zeigt sie nach Aufnahmezeit in Blöcken (je Album, neuer Block nach 30 Minuten Pause);
  „Album beginnt hier“ (Block oder ein Bild der Vorschau) setzt die Auto-Add-Zeit des gewählten Albums sofort auf dem
  Server (`updateAlbum`, ersetzt die bisherigen Zeiten, 1 ms vor der Aufnahme), legt ein neues Album ab diesem Bild an
  (`createAlbum`) oder entfernt die Auto-Add-Zeit eines Albums, das innerhalb des Imports beginnt; danach wird neu
  zugeordnet, ohne nochmals hochzuladen. „Vorschau zeigen“ eines Blocks zeigt das kleine Vorschaubild, das die Kamera in
  die Exif-Daten des JPEG schreibt (nur der Anfang der Datei wird gelesen, nichts dekodiert), 60 Bilder auf einmal; Videos
  und geteilte Dateien ohne Vorschau. Ein Upload, der länger als 23 Stunden auf seinen Commit wartet, wird vergessen und
  beim nächsten Wählen des Verzeichnisses nochmals hochgeladen (der Server löscht Uploads nach 24 Stunden).

### 2.8 Administration
- Nutzer: Suche, Details (Administrator, Editor), Zuordnung zu Gruppen und direkt zu Alben, löschen.
  Die Mitgliedschaft in einer Gruppe kann zeitlich begrenzt sein: mehrere getrennte Zeiträume je Gruppe, auf den Tag
  genau (erster und letzter Tag einschliesslich, Ortszeit des Browsers; der Server speichert `[from, until)`).
  Umgesetzt im neuen Client (`membership.rs`, `components/membership_list.rs`); der alte Client sendet nur „immer“.
  Der Server prüft die Zeiträume bei jedem Zugriff (`DefaultAuthorizationManager`). Die Zeiträume lassen sich auf der
  Nutzerseite (Gruppen) und auf der Gruppenseite (Nutzer) bearbeiten, beide mit `MembershipList`.
- Gruppen: Suche, anlegen, löschen (Mutation `removeGroup`, nur neuer Client; entfernt die Gruppe auch aus den
  Mitgliedschaften aller Nutzer), Name ändern, FNCH-Teilnehmer-ID, Mitglieder und Alben zuordnen, Mitglieder- und
  Albumzahl in der Liste.
- Album verwalten: Auto-Add-Zeit, FNCH-Veranstaltungs-ID, Nutzer und Gruppen mit Zugriff. Im neuen Client
  umgesetzt (`pages/admin/album_manage.rs`); der Einstieg „Verwalten“ steht im Album bei den Administratoren. Die
  Auto-Add-Zeit zeigt die lokale Zeit auf 15 Minuten gerundet und sendet UTC.
- „Gruppen von Swiss Equestrian updaten“ (Übersicht): liest die vom Viewer gespeicherten Teilnehmer (`.fnch.json` im Album, vom Koordinator täglich nachgeführt) aller Alben mit FNCH-ID und trägt fehlende
  Teams als Betrachter ein. In den Albumeinstellungen holt „Ergebnisse jetzt abrufen“ die Daten eines Albums sofort. Die vielen „update group“-Commits entstehen hier.
- „Photos synchronisieren“: erzeugt ein Shell-Skript mit temporärem Passwort und `git clone --bare` oder
  `git fetch <url> master:master` je Album (mit Fehlersammlung). Das ist die Backup-Funktion. Im neuen Client
  (`pages/sync/`) mit Unterschieden: Namen und Adressen werden mit einfachen Anführungszeichen für die Shell
  geschützt (auch Apostrophe), Alben auf der obersten Ebene bekommen kein `mkdir -p ''` mehr (das schlug im alten Skript
  fehl), Alben sind nach Pfad sortiert, und der Text steht in einem Kopierfeld von PatternFly. Der Einstieg „Alben
  sichern (Sync)" steht im Menü bei der Verwaltung.

### 2.9 FNCH-Anbindung
- Der Browser ruft direkt `info.swiss-equestrian.ch` auf (Startlisten, Ergebnisse). Bekannte Reiter (aus Gruppen)
  werden in Listen hervorgehoben. Seiten: Veranstaltung, Tag, Startliste.

## 3. Schnittstellen, die der Client voraussetzt

### REST
- `GET /rest/album/{a}/{e}/thumbnail?maxLength=N` (JPEG, Stufen bis 3200)
- `GET /rest/album/{a}/{e}/videothumbnail?maxLength=N` (MP4, Range-Anfragen für Wiedergabe)
- `GET /rest/album/{a}/{e}/original`
- `POST /rest/import/{name}` (Body = Datei)
- Antworten sind mit Bearer-Token geschützt; Bilder werden per XHR als Blob geladen (kein `<img src>` mit URL).

### GraphQL (vom Angular-Client benutzt)
Queries: `listAlbums` (Versionen und Details), `albumById` (Einträge, Labels, Einstellungen), `groupById`, `userById`,
Nutzer- und Gruppenlisten, Berechtigungen (`UserPermissions`), `currentUser`, `listPendingRequests`,
`pollCommitState`, Albumliste für den Import. Mutations: `requestAccess`, `createUser`, `removeRequest`, `updateUser`,
`removeUser`, `createGroup`, `updateGroup`, `updateAlbum`, `createAlbum`, `updateAlbumEntry`, `mutate`
(Stichwortänderungen gebündelt), `enqueueCommit`, `createTemporaryPassword`, `updateCredentials`.
Subscription: `albumModified` (über WebSocket, `web-socket-link.ts`).
Der Server hat 11 Queries und 17 Mutations; der Client benutzt 10 und 14 davon (Abgleich in §5).

### Git
- `/git/<albumId>` mit Basic-Auth (Nutzer-ID + temporäres Passwort): `git clone --bare` und `git fetch` für den
  Sync und das Backup.

## 4. Was das für Architektur-Entscheidungen heisst

- **Eintragsliste als ganzes Dokument:** `albumById.entries` liefert alle Einträge. Ein neuer Server sollte
  dieselbe Antwort liefern (Vertrag), darf sie aber inkrementell (nach `version`) oder komprimiert ausliefern, ohne
  die Abfrage zu ändern.
- **Browser-Import mit File System Access:** Upload geschieht Datei für Datei mit Wiederholung, ohne
  Teilübertragung. Dort liesse sich Wiederaufnahme (Range/Chunks) ergänzen, ohne die UI zu ändern.
- **Commit-Grösse:** der Client committet alle hochgeladenen Dateien eines Albums auf einmal (der 4 785-Dateien-Commit
  in Frauenfeld). Ein Limit pro Commit wäre eine kleine UI-Änderung.
- **Vorschauen sind stufenweise abrufbar** (100, 800, 1600, 3200). Der Client toleriert grössere Stufen, wenn die kleine
  fehlt (`maxShift`). Das erlaubt, kleine Stufen zuerst zu erzeugen.
- **Videos nur als MP4-Stufen 800/1600**; Originalvideos lädt der Client nie.
- **Diashow, Stichwort-Entwurf, Offline-Liste liegen im Browser**, nicht auf dem Server.
- **Backup und Sync über Git-HTTP** (`/git`) bleiben ein fester Vertrag (Anleitung im UI, Skript-Generator).

## 5. Abgleich mit dem Server-Schema [gemessen per Skript, Stand `schema.graphqls`]

Quelle: alle `*.graphql` des Angular-Clients gegen `raoa-viewer/src/main/resources/graphql/schema.graphqls`.

- Jede Operation des Clients existiert im Schema. Es gibt keine unbekannten Felder oder Operationen. Der Treffer
  „Mutation `id`“ in der ersten Auswertung war ein Fehler meines Skripts (Feld `id` im Ergebnis von `updateUser`).
- **Genutzt** (Angular): 10 von 11 Queries, 14 von 17 Mutations (das Schema hat 17 Mutations, nicht 22), die
  Subscription `albumModified`.
- **Vom Angular-Client nicht benutzt:**
  - Query `previewImport` (Java vorhanden).
  - Mutation `commitImport` (Ersatz durch `enqueueCommit` mit Job und Polling; Java vorhanden).
  - Mutation `setCanManageUserFlag`, Mutation `setAlbumVisibility` (Java vorhanden; der Client nutzt stattdessen
    `updateUser` mit `UserUpdate`).
- **Felder, die der Client nie abfragt:** `Album.keywordCounts`, `Album.canAccessedBy`,
  `Album.titleEntry`, `Album.albumEntry`, `AlbumEntry.thumbnailUri`, `AlbumEntry.originalUri`, `AlbumEntry.width`,
  `AlbumEntry.height`, `AlbumEntry.cameraManufacturer`, `AlbumEntry.focalLength`, `User.newestAlbumCanAccess`,
  `User.authentications`, `RegistrationRequest.requestAlbum`, `ImportedFile.albumEntry`. Der Client baut URLs selbst
  zusammen (`/rest/album/…`), `keywordCounts` rechnet er im Browser.
- Alle Eingabefelder (`AlbumUpdate.newAlbumTitle`, `UserUpdate.removeTemporaryPasswords`, …) kommen im Client-Code
  vor. Ein einzelnes Feld (`UserVisibilityUpdate.visibility`) habe ich im Client nicht gefunden.
- Der Rust-Client hat nur vier Operationen (`AlbumContent`, `AllAlbumVersions`, `GetAlbumDetails`,
  `UserPermissions`). Seine `schema.graphql` ist inhaltlich identisch mit der des Servers (Diff ohne Unterschiede,
  Leerzeichen ignoriert).

Folgerung: Der Vertrag, den ein neuer Server mindestens erfüllen muss, besteht aus 10 Queries, 14 Mutations und der
Subscription. Die vier ungenutzten Operationen und die oben genannten Felder können zunächst entfallen oder bleiben
nur aus Kompatibilitätsgründen. Ob andere Clients (Skripte, mobile Apps) sie nutzen, ist unbekannt.

## 6. Stand des Rust-Clients (`raoa-viewer-client-rust`) [Code gelesen; Raster und Anmeldung im Browser geprüft]

Yew 0.23, `patternfly-yew` 0.10 (PatternFly 6), `yew-nested-router` 0.9 (Fork). Routen: siehe `routing-next.md` §3
(Albumliste, Raster, Einzelansicht sind Seiten, die übrigen Platzhalter). Die Spalte „Rust“ gilt nach Durchsicht der Quellen und gezielter Suche.

| Funktion (Abschnitt oben) | Rust |
|---|---|
| Google-Login, Token-Prüfung (2.1) | ja: Anmeldefenster über der Seite (ohne Route), Ablauf des Tokens, „Ohne Anmeldung weiter“, Abmelden; weitere OIDC-Anbieter per Weiterleitung (Code mit PKCE) |
| Verwaltung: Anträge (annehmen, ablehnen, einem Nutzer zuordnen), Nutzerliste mit Suche, Nutzer bearbeiten (Administrator, Editor, Gruppen, Alben, löschen), Gruppenliste mit Anlegen, Gruppe bearbeiten (Name, FNCH-ID, Nutzer, Alben) (2.8) | vorhanden (Seiten `/admin/requests`, `/admin/users[/:id]`, `/admin/groups[/:id]`; die Seite „Menü“ `/overview` zeigt das Konto und die Verwaltung für Administratoren) |
| Zugang beantragen (2.1) | vorhanden (neuer Client): Karte „Zugang beantragen“ in Albumliste und Übersicht, solange der Nutzer angemeldet, aber nicht freigeschaltet ist; danach „Zugang beantragt“ |
| Tokens, Hinweis „N neue User“ (2.1, 2.8) | Tokens im neuen Client auf der Sync-Seite (anlegen, Liste, Widerrufen); Hinweis „N offene Anträge“ auf „Verwalten“ vorhanden |
| Heller und dunkler Modus | vorhanden: `index-yew.html` setzt die Klasse `pf-v6-theme-dark` auf `<html>` nach `prefers-color-scheme` des Systems, auch bei offener Seite; eigene Farben nur als PatternFly-Tokens (`--pf-t--global--…`), ausser auf dem Foto (Overlay, Häkchen) |
| Albumliste mit Titelbild (2.2) | vorhanden (Karten, Titelbild, Ladefortschritt) |
| Suche, Offline-Schalter, Live-Updates der Albumliste (2.2) | Suche und Offline-Schalter vorhanden (Knopf je Karte, Filter „Offline“ in der Adresse `offline`); Aktualisierung ohne Subscription: die Liste wird neu abgefragt, wenn der Tab wieder sichtbar wird (frühestens nach 30 s) und alle 5 Minuten, solange sie offen ist; zusätzlich Sofort-Updates über die Subscription `albumModified` (Websocket, `utils/live.rs`): die Liste fragt sofort neu, ein Offline-Album wird nachgeführt, und das offene Raster liest sein Album neu (lokal getestet: Änderung nach 16 s sichtbar, Server prüft das Token aus `connection_init`) |
| Foto-Raster mit Tagesüberschriften, Laden nach Sichtbarkeit (2.3) | vorhanden (nur die sichtbaren Reihen im DOM, flüssig mit 20 000 Fotos im Test) |
| Filter: Medientyp, Tags (und/oder mit Zähler), Tag, Reduktion (2.3) | vorhanden (Panel über dem Raster, alles in der Adresse, gilt auch in der Einzelansicht; alle Einstellungen werden mit „und“ verknüpft, `content_type` kommt neu in die lokale Datenbank) |
| Auswahlmodus im Raster (Schaltfläche „Auswählen“, Klick wählt, „Alle“/„Keine“, Adresse `select`) (2.3) | vorhanden (Shift-Klick wählt den Bereich seit dem letzten Klick; Strg-Klick ist im Auswahlmodus nicht nötig) |
| Stichworte auf der Auswahl hinzufügen und entfernen (2.3) | vorhanden: Änderungen werden lokal gesammelt (IndexedDB `pending_keywords`, überleben Neuladen), „Speichern (n)“ sendet sie in einem `mutate`, „Abbrechen“ verwirft sie; das Gegenteil einer wartenden Änderung hebt sie auf. Speichern braucht eine Verbindung |
| Diashow (2.3): Auswahl „Zur Präsentation“ / „Aus Präsentation“ | vorhanden (neuer Client; IndexedDB-Store `diashow`) |
| Zoom des Rasters (2.3) | vorhanden (neuer Client): Knöpfe „Größer“/„Kleiner“, Strg+Mausrad (Trackpad-Pinch), Zwei-Finger-Pinch; 7 Stufen, gemerkt in localStorage `raoa.zoom` |
| Einzelansicht: Swiper, Zoom, Vorgänger/Nachfolger (2.4) | vorhanden; Vollbild (neu): Knopf im Overlay und Taste `F` setzen die Bildfläche (Pfeile, Zähler, Swipe bleiben) in den Vollbildmodus, Esc beendet ihn |
| Position beim Scrollen im Album (neu) | vorhanden: ein Schild oben rechts zeigt Tag und Uhrzeit der Aufnahme im oberen Drittel, solange gescrollt wird und 1,5 s danach |
| Titelbild des Albums setzen (neu, nur neuer Client) | vorhanden: Knopf „Als Titelbild“ im Detailpanel der Einzelansicht, für Editoren mit Zugriff auf das Album (`updateAlbum`); die Mutation sucht das Bild über den **Dateinamen** (`newTitleEntry`), nicht über die Eintrags-ID; das Album zeigt es nach wenigen Sekunden (lokal getestet) |
| Metadaten (Kamera, Belichtung, Stichworte) anzeigen (2.4) | vorhanden (Anzeige; Stichworte ändern im Detailpanel, wartet auf „Speichern“ im Album) |
| Download, Teilen (2.4) | vorhanden (neuer Client): Foto im Original, Video als Umwandlung in 1600 oder 800 Pixel (Auswahl im Detailpanel, wie im klassischen Client); Teilen mit `navigator.share`, wenn der Browser es kann. Video abspielen vorhanden |
| Detailpanel der Einzelansicht (Name, Aufnahme, Kamera, Tags, Aktionen) | vorhanden (neuer Client): Tags hinzufügen und entfernen (wartet wie im Raster auf „Speichern“ im Album), rechts neben dem Foto ab 900 px, darunter per Info-Knopf (`info` in der Adresse) |
| Präsentationsfenster (2.5) | vorhanden (neuer Client): `/next/presentation`, zufälliges Foto der Diashow alle 5 s, Nachricht „Jetzt zeigen“ aus der Einzelansicht über einen `BroadcastChannel`, Doppelklick = Vollbild; Knöpfe „Zur Präsentation“ und „Jetzt zeigen“ in der Einzelansicht, Link im Menü; die Knöpfe erscheinen nur, solange ein Präsentationsfenster offen ist (ebenso Chromecast-Knöpfe nur bei bestehender Verbindung, Tag-Editor und „Auswählen“ nur für Editoren) |
| Lokaler Cache: IndexedDB für Alben und Einträge, Cache API für Bilder (2.6) | vorhanden |
| Speicheranzeige, Daten löschen (2.6) | vorhanden (neuer Client, Seite Übersicht: Belegung laut `navigator.storage.estimate`, „Gespeicherte Daten löschen“ leert Alben, Einträge und Bilder, nicht die wartenden Änderungen) |
| Offline-Download (2.6) | vorhanden (neuer Client): je Album ein Schalter in der Albumliste; lädt Einträge und je Foto die Stufen für Raster und Bildschirm, beim Öffnen der Liste nachgeführt, solange die Seite offen ist; Videos nur als Standbild; gegen einen echten Server getestet (Album mit 10 Einträgen: 30 Vorschaubilder im Cache, ohne Netz laden Album und Einzelansicht; ohne Verbindung zeigt das Album eine Warnung statt der Fehlerseite) |
| Import, Album erstellen (2.7) | vorhanden (neuer Client) |
| Nutzer, Gruppen, Album verwalten (2.8) | vorhanden (neuer Client); das Album lässt sich dort auch umbenennen (neu; der Titel in der Kopfzeile zieht nach, sobald der Server den Namen in seinen Index geschrieben hat, nach etwa 10 Sekunden) |
| Sync-Skript (2.8) | vorhanden (neuer Client) |
| FNCH-Update (2.8) | vorhanden (Knopf auf der Seite „Verwalten“, `pages/admin/fnch.rs`: liest die Veranstaltungen im Browser, setzt Gruppen auf die Alben; gegen den echten Dienst nicht getestet) |
| FNCH-Seiten (2.9) | vorhanden (neuer Client): `/fnch/:veranstaltung`, `…/day/:tag`, `…/startlist/:liste`, Links „Startlisten“ und „Rangliste“ (info.fnch.ch, externes Fenster) im Album; gegen den echten Dienst getestet (Veranstaltung 59025: Tag- und Startlisten-Seite, Gruppen-Update) |
| Timescoring-Ergebnisse (neu, nur neuer Client) | vorhanden: Label `timescoring-event` am Album, Seite `/albums/:id/results?class=…` (Rang, Dressur, Marathon, Hindernisse, Gesamt je Klasse), Label `timescoring-name` an der Gruppe hebt Fahrer hervor (Namen mit `;`). Der Viewer liest menuitslagen.nl nur auf Anfrage (während der Veranstaltung alle 10 Minuten, fehlende Daten auch später) und schreibt `.timescoring.json` im Album nur bei Änderungen. Mit den echten Dateien dreier Veranstaltungen getestet (Parser), der Abruf durch den Viewer selbst nicht |
| Startzeiten der Fahrer, Foto-Suche (neu, nur neuer Client) | vorhanden: ein Klick auf den Namen in der Ergebnisliste zeigt den Start der Dressur (mit Datum) und die Zeiten der acht Hindernisse des Marathons; jede Zeit führt ins Album zum ersten Foto ab 30 s davor (kein Link, wenn innerhalb von 20 Minuten kein Foto folgt). Quelle: `volgorde` der Dressur und `created_at` der Hindernisergebnisse (Erfassungszeit, etwa Ende der Durchfahrt); die Kegel (Cones) haben pro Fahrer nur Reihenfolge und Dauer; den Start dort liefern die Teamergebnisse für 33 von 84 Fahrern, die übrigen berechnet der Client aus der Startreihenfolge (4 Minuten je Platz, mit „ca.“ gekennzeichnet; an den bekannten Startzeiten auf die Minute genau geprüft) Mit echten Daten einer Veranstaltung (87 Starter) gelesen, Foto-Links mit verschobenen Zeiten getestet |

Von 15 Zeilen sind 6 ganz oder teilweise vorhanden. Die Datenschicht (GraphQL, IndexedDB,
Thumbnails) ist die brauchbare Grundlage; die Oberfläche ist ein Experiment.

### Router

Der Fork `/sandbox/yew-nested-router` (Version 0.9.0, Commit „read and write query parameters in the router“)
liest und schreibt Query-Parameter (`#[target(query)]`, `#[target(query = "name")]`, `#[target(params)]`). Er
baut auf **Yew 0.23** und Rust-Edition 2024. Der Client steht auf Yew 0.21 und `patternfly-yew` 0.6.3, die API
von `Target::parse_path` hat sich geändert (zweiter Parameter für Query). Ein Umstieg auf den Fork zieht also
Yew 0.23 und eine dazu passende `patternfly-yew`-Version nach sich; ob es sie gibt, ist ungeprüft (kein Netz).

## 7. Offen
- Verhalten und Grenzen bei 15 000 Einträgen (Laden, Layout, IndexedDB) im Browser messen, vor allem das Scrollen.
- Fehlerfälle (Offline-Konflikte beim Speichern von Stichworten) genauer lesen.
- Autorisierungsregeln (wer sieht welches Album, Vererbung über Gruppen) stehen im Server (`AccessManager`), nicht
  hier erfasst.
