# Entwurf: Routing, Umschaltung und Anmeldung des neuen Clients (`/next`)

Stand: Routen (§3, §4, §8) sind umgesetzt und getestet (`src/pages/app/routing.rs`, `params.rs`), der Rest ist Entwurf. Grundlage: Code des Angular-Clients
(`raoa-viewer-client`), des Rust-Clients (`raoa-viewer-client-rust`), des Viewers (`ViewController`,
`ResourceServerConfig`) und des Router-Forks `/sandbox/yew-nested-router` (0.9.0, Yew 0.23). Der Prototyp dazu liegt
als Artefakt vor (Desktop und Handy). Das Funktionsinventar steht in `ui-funktionen.md`.

## 1. Entscheidungen

| Frage | Entscheid |
|---|---|
| Wo läuft der neue Client? | Unter `/next/`, im selben Viewer wie der alte (beide gebündelt). |
| Umschaltung | Pro Anwender im Browser (`localStorage`), umschaltbar während der Sitzung. |
| Zukunft | Der alte Client wird entfernt. `/next` fällt dann weg, die Adressen bleiben gültig. |
| Zustand in der URL | So viel wie möglich: Pfad für die Seite, Query für Filter, Auswahl und Ansicht. |
| Router | Fork `yew-nested-router` 0.9 mit Query-Parametern. Er braucht Yew 0.23 (neue `patternfly-yew`-Version laut Anwender vorhanden). |
| Anmeldung | Mehrere Provider, nicht nur Google. Das Backend kann das noch nicht (§6). |

## 2. Leitlinien

1. **Die Pfade dürfen vom alten Client abweichen.** Sie folgen dem Routenbaum des neuen Clients. Alte Links
   (`/album/:id/media/:m`) werden nicht umgeschrieben; wer den alten Client abschaltet, nimmt das in Kauf. Die
   Umschaltung (§7) bildet deshalb Seite für Seite ab, nicht per Präfix.
2. **Die Query-Namen des Filters bleiben die des alten Clients** (`keyword`, `c`, `tf`, `tu`, `tr`, `t`, siehe §4),
   auch im neuen Client. So überlebt der Filter das Umschalten.
3. **Der Router kennt `/next` nicht.** Der Basispfad kommt über die Router-Eigenschaft `base` (oder `<base href>`), die
   `Target`-Enums enthalten ihn nicht. Beim Abschalten des alten Clients wird die Basis leer.
4. **Es gibt keine Login-Route.** Ist die Sitzung abgelaufen, liegt das Anmeldefenster über der aktuellen Seite
   (siehe §5). Die Adresse und der Verlauf ändern sich dabei nicht.
5. **„Aufwärts“ folgt dem Routenbaum**, nicht dem Browser-Verlauf.

## 3. Adressen

Basis: `/next` (später leer). Umgesetzt in `AppRoute`.

| Neu | Seite | Alt (Angular) | Rolle |
|---|---|---|---|
| `/` | zeigt die Albumliste | `/` | alle |
| `/albums` | Albumliste (`?q=`, `?offline`) | `/album` | registriert |
| `/albums/:id` | Foto-Raster mit Filter, `?select` | `/album/:id` | registriert |
| `/albums/:id/entry/:entry` | Einzelansicht, trägt den Filter, `?info` | `/album/:id/media/:m` | registriert |
| `/albums/:id/manage` | Album verwalten | `/album/:id/manage` | Admin |
| `/overview` | Übersicht | `/welcome` | angemeldet |
| `/admin` | Verwaltung (Einstieg) | – (neu) | Admin |
| `/admin/requests` | Anträge | `/process-pending-requests` | Admin |
| `/admin/users`, `/admin/users/:id` | Nutzer | `/manage-users`, `/manage-users/user/:id` | Admin |
| `/admin/groups`, `/admin/groups/:id` | Gruppen | `/manage-teams`, `/manage-teams/:id` | Admin |
| `/import` | Import | `/import` | Editor |
| `/sync` | Sync-Skript | `/sync` | Admin |
| `/presentation` | Präsentationsfenster | `/presentation` | registriert |
| `/auth/callback` | Rückkehr vom Provider (keine Seite, noch nicht gebaut) | `/login` | – |

Noch nicht in `AppRoute`: die FNCH-Seiten (`/svps/...`). Ihre Struktur im alten Client ist zu klären. Die Seiten
ausser Albumliste, Raster und Einzelansicht zeigen vorläufig nur einen Hinweis.

**Keine Aliase.** Die Adresse hat einen Pfad; der Router parst genau diesen. Eine abschliessende `/` (`/albums/`)
parst der Router 0.9 nicht mehr. Dafür genügt vor dem Router ein Schritt, der sie entfernt (`replaceState`).

Eine Adresse, die nicht passt, landet heute noch stumm in der Albumliste (`default` des Routers). Geplant: eine
Seite „Adresse unbekannt“ mit Weg zur Albumliste.

## 4. Query-Vertrag

Unverändert vom alten Client (aus `show-single-media.component.ts`, `parseFilterParams`):

| Name | Bedeutung | Format |
|---|---|---|
| `keyword` | gewählte Tags | durch Komma getrennt, jedes mit `encodeURI` |
| `c` | Tag-Verknüpfung | `a` (und, Standard) oder `o` (oder) |
| `tf`, `tu` | Zeitraum von, bis | ganze Zahlen (Einheit nicht geprüft, vermutlich Millisekunden) |
| `tr` | „Anzahl Fotos reduzieren“, Schritt | ganze Zahl, fehlt = keine Reduktion |
| `t` | Medientyp | `p` nur Fotos, `v` nur Videos, fehlt = alle |

Neu im neuen Client:

| Name | Seite | Bedeutung |
|---|---|---|
| `select` | Raster | Auswahlmodus; Liste der gewählten Einträge, leer = Modus an, keine Auswahl |
| `focus` | Raster | Eintrag, zu dem das Raster beim Öffnen scrollt. „Aufwärts“ und die Brotkrume aus der Einzelansicht setzen ihn auf das gezeigte Foto; das Raster schreibt ihn selbst (`replace`, nach 400 ms Ruhe) auf die Zeile im oberen Drittel, damit auch „Zurück“ des Browsers die Stelle wiederfindet |
| `info` | Einzelansicht | Detailpanel offen (am Handy) |
| `q`, `offline` | Albumliste | Suche, nur Offline-Alben |

Der Tagesfilter des Prototyps ist kein eigener Parameter, sondern ein Zeitraum `tf`/`tu`. Die Einzelansicht trägt die
Filterparameter weiter, damit Vor und Zurück im selben Ausschnitt bleiben und „Aufwärts“ den Filter wiederherstellt.

Grenze: Eine Auswahl von Tausenden Einträgen passt nicht in eine Adresse. Vorschlag: `select` nimmt höchstens 50
Einträge auf. Grössere Auswahlen bleiben im `history.state` (überlebt Neuladen, aber keinen geteilten Link). Die
Grenze ist noch offen. Umgesetzt: bis 50 Einträge stehen in der Adresse, bei mehr bleibt nur `select=` (Modus an) und die Auswahl lebt in der Seite.

## 5. Verlauf und Anmeldung

### Verlauf (push oder replace)

| Aktion | Verlauf |
|---|---|
| Seite öffnen (Album, Einzelansicht, Verwaltung), „Aufwärts“, Navigationspunkt | push |
| Filter ändern, Auswahl ändern, Suchtext, Info-Panel | replace |
| Vor oder Zurück im Einzelbild | replace (Zurück führt aus dem Album, nicht durch 20 Bilder) |
| Abschliessenden Schrägstrich entfernen und Rückkehr vom Provider | replace |

„Aufwärts“ steht in der Kopfzeile (am Handy als Pfeil, am Desktop als Brotkrumen). Es nimmt `AppRoute::parent()`:
Einzelansicht zum Raster mit dem gleichen Filter, Raster zur Albumliste, Antrag zur Verwaltung.
Die Navigation (Seitenleiste ab 1200 px, darunter Tabs am unteren Rand) führt zu den Hauptseiten Alben, Übersicht und
Verwalten. Jede Brotkrumenspur beginnt mit einer dieser Seiten; der Pfeil „aufwärts“ der Albumliste und der
Verwaltung entfällt, weil sie oben stehen.

### Das Problem im alten Client [Vermutung aus dem Code]

Der Guard (`auth-guard.service.ts`) schickt bei ungültigem Token auf `/login?target=…`. Nach der Anmeldung zeigt
`login.page.ts` das Ziel mit `skipLocationChange: true`. Die Adresse bleibt `/login`, und der Verlauf enthält
Login oder Google an der Stelle, wo das Ziel stehen sollte. „Zurück“ führt dann zum Login.

### Ablauf im neuen Client

**Umgesetzt (Google):** Der Datenzugriff fragt nicht mehr selbst bei Google an. Braucht eine Abfrage eine Sitzung und
es gibt keine gültige (gespeichertes Token fehlt oder ist abgelaufen), setzt `DataAccess` den Zustand
`LoginState::Required` und wartet. Das Anmeldefenster (`components/login.rs`) liegt über der Seite, Adresse und
Verlauf bleiben unverändert. Es zeigt pro Provider aus `/config` (`login::providers`) einen Anmeldeknopf; bei Google
ist das der Knopf von Google Identity Services, der ein ID-Token liefert. Nach der Anmeldung speichert
`update_token` das Token (`localStorage["jwt"]`) und setzt den Zustand zurück; die wartenden Abfragen laufen weiter.
„Ohne Anmeldung weiter“ schliesst das Fenster, ohne es bei jeder Abfrage wieder zu öffnen (nur noch gespeicherte
Daten); der Knopf „Anmelden“ in der Kopfzeile öffnet es wieder. Kommt die Seite aus dem Browser-Cache zurück
(`pageshow`) oder meldet sich ein anderer Tab an (`storage`), wird das gespeicherte Token neu geprüft.

**Umgesetzt (Weiterleitung, Provider mit `kind: oidc` aus `/config`, `login/oidc.rs`; im Browser nur mit einem Mock-Anbieter getestet):**

```
Token ungültig oder fehlt
  → Seite bleibt, Adresse bleibt
  → Anmeldefenster mit den Providern aus /config über der Seite
  → Provider wählen: state (Nonce) + Ziel-URL in sessionStorage, Weiterleitung
  → Provider schickt zurück auf  /auth/callback/<provider>?code=…&state=…
  → Code gegen Token tauschen (PKCE), Token speichern
  → history.replaceState auf die gemerkte Ziel-URL  → Seite lädt dort neu
```

Die Route `AppRoute::Auth` (`/auth/callback/:provider`, Query `code`, `state`, `error`) und die Seite
`pages/app/auth_callback.rs` tauschen den Code gegen das ID-Token (`LoginMethod::Redirect`, Knopf „Anmelden mit …“).
Der Server prüft das ID-Token (Audience = Client-ID). Es gibt keinen Refresh: nach Ablauf erscheint das Fenster wieder.
**Beim Anbieter (PocketID) einzutragen:** `<viewer>/next/auth/callback/<id>` zusätzlich zu `<viewer>/login` (alter Client); `<id>` steht in `/config` unter `loginProviders`.

Das Ziel steht nicht in der Rückkehradresse, sondern wird über die `state`-Nonce in `sessionStorage` gefunden. So
bleibt die Adresse am Provider kurz, und es lässt sich nichts über sie einschleusen. Die Rückkehradresse ist je
Provider fest zu registrieren: `/next/auth/callback/<provider>` heute, später `/auth/callback/<provider>`. Beide
eintragen, solange beide Clients leben (der alte Client nutzt `/login`).

Ein Token läuft im laufenden Betrieb ab: Das Fenster erscheint bei der nächsten Abfrage nach dem Ablauf. (Eine Antwort
401 des Servers öffnet es noch nicht.) Nicht gespeicherte Änderungen (Stichworte) liegen lokal und gehen dabei nicht verloren.

## 6. Mehrere Login-Provider

**Stand heute (gelesen):**

- `/config` liefert nur `googleClientId` (`ViewerProperties.ClientProperties`).
- Der Resource Server prüft Tokens gegen einen einzigen Schlüsselsatz
  (`spring.security.oauth2.resourceserver.jwt.jwk-set-uri=https://www.googleapis.com/oauth2/v3/certs`).
- Die Benutzerzuordnung kennt aber schon eine Herkunft: `AuthenticationId` hat `authority` und `id` (`sub`),
  siehe `DefaultAuthorizationManager`. Die Ableitung von `authority` aus dem Token habe ich nicht im Detail geprüft.
- Der alte Client und der Rust-Client benutzen die Google-Bibliotheken (`angular-oauth2-oidc`,
  `google-signin-client`). Diese sind auf Google zugeschnitten.

**Vorschlag Backend:**

1. `/config` liefert eine Liste:
   `loginProviders: [{id, title, issuer, clientId, scopes}]`. `googleClientId` bleibt für den alten Client.
2. Mehrere Aussteller prüfen: Spring Securitys `JwtIssuerAuthenticationManagerResolver` mit je einem Decoder pro
   konfiguriertem Aussteller (Schlüsselsatz über OIDC-Discovery). Die Konfiguration kommt in `ViewerProperties`.
3. `authority` pro Aussteller festlegen (`google`, …). Bestehende Benutzer behalten `google` und `sub`.
4. Offen: Konten verknüpfen. Dieselbe Person mit zwei Providern hat zwei `AuthenticationId`. Soll sie ein Benutzer
   sein, braucht es Verknüpfung (per Admin oder durch gleiche verifizierte E-Mail). Das ist eine
   Sicherheitsentscheidung: Verknüpfen über die E-Mail ist nur sicher, wenn der Provider sie bestätigt
   (`email_verified`).

**Vorschlag Client:**

- Einheitlicher Ablauf für OpenID Connect: Authorization Code mit PKCE, ohne Client-Secret. Im Browser selbst
  umgesetzt (Discovery, Weiterleitung, Code-Tausch), unabhängig von einer Provider-Bibliothek.
- Die Google-Schaltfläche (Google Identity Services, `google-signin-client`) kann als Zusatz bleiben, ist aber
  nicht der Weg für andere Provider.
- Der Token-Speicher hält pro Sitzung `{provider, id_token, ablauf}`. Der Server erkennt den Provider am `iss` im
  Token, der Client schickt nur den Token.
- Anmeldefenster: Liste der Provider aus `/config`, eine Schaltfläche pro Provider.

Offen für dich: Welche Provider sollen es sein (Apple, Microsoft, ein eigener Keycloak)? Davon hängt ab, ob die
Anmeldung für einen Provider ohne `email` oder ohne `name` im Token auskommen muss.

## 7. Umschalten zwischen den Clients

**Wert:** `localStorage["raoa.ui"]` mit `classic` oder `next`. Gilt pro Browser, nicht pro Konto.

**Stand: umgesetzt.** Beide Einstiegsseiten (`raoa-viewer-client/src/index.html`, `raoa-viewer-client-rust/index-yew.html`)
enthalten vor allem anderen dasselbe kleine Skript (`PAGE` = `classic` oder `next`):

- Gewählt wird nach `?ui=classic|next` (wird gespeichert und aus der Adresse entfernt), sonst nach dem gespeicherten
  `raoa.ui`, sonst nach dem Standard des Servers (`window.raoaDefaultUi`).
- Der alte Client leitet nach `/next/…` weiter, wenn die Seite im neuen Client existiert (`toNext`: Alben, Album,
  Eintrag, Album verwalten, Übersicht, Verwaltung, Sync, Import, Präsentation). Nur Seiten ohne Gegenstück (Anmeldung,
  Zugriff anfragen, die Startlisten `/svps`) bleiben klassisch, auch bei gespeichertem `next`.
- Der neue Client kennt alle Seiten und leitet über `toClassic` zurück (`/albums/:id/entry/:e` zu
  `/album/:id/media/:e`, `/overview` zu `/welcome`, …). Die Query bleibt dabei erhalten (§2).
- `window.raoaUi.switchTo('classic'|'next')` setzt den Wert und lädt die gleiche Seite im anderen Client. Bedienung:
  Menüeintrag „Neue Oberfläche ausprobieren“ im alten Client, Verweis „Klassische Oberfläche“ in der Kopfzeile des
  neuen (`AppRoute::classic_url()`, mit den Filterparametern).

**Standard ohne Wahl:** `viewer.new-ui` (`ViewerProperties.isNewUi()`, Standard `true`: der neue Client) bestimmt nur noch den Standard
für Anwender ohne gespeicherten Wert. Der Viewer liefert ihn als `/ui-default.js` (`window.raoaDefaultUi`, no-cache).
Zum Abschalten des alten Clients wird der Standard `next` und später der alte Client entfernt.

**Viewer:**

- `ViewController.index()` liefert immer die klassische `index.html` (jetzt auch `/process-pending-requests` und
  `/presentation`); `/next` leitet auf `/next/`.
- `NextClientConfig` / `NextClientResolver` liefern `classpath:/resources/next/` unter `/next/**`: Dateien wie sie
  sind, jede andere Adresse ohne Dateiendung als `index.html` (Neuladen von `/next/albums/…` geht), fehlende Dateien
  (`.wasm`, `.js`) bleiben 404.
- Trunk: `public_url = "/next/"`, `dist = target/classes/resources/next`; das Umbenennen auf `index-yew.html` im
  `pom.xml` entfällt.

**Service Worker und Manifest:** Der Rust-Worker ist unter `/next/sw-yew.js` mit Bereich `/next/` registriert,
das Manifest hat `start_url`, `id` und `scope` `/next/`. Der Angular-Worker (Bereich `/`) leitet Navigationen nach
`/next/…` nicht mehr auf seine `index.html` um (`navigationUrls` in `ngsw-config.json` schliesst `/next` aus). Trifft
eine Navigation trotzdem auf ihn, lädt die Weiche einmal mit `ngsw-bypass=true` neu.

**Daten im Browser:** Beide Clients nutzen IndexedDB und die Cache API auf demselben Ursprung. Die Namen der
Datenbanken und Caches müssen verschieden sein, sonst überschreiben sie sich. Ich habe die Namen nicht verglichen.
Ob beide den Offline-Bestand teilen sollen, ist offen (ein gemeinsamer Bestand spart Platz, bindet aber die
Datenformate aneinander).

**Abschalten des alten Clients:** `Router base` leeren, Trunk `public_url = "/"`, `/next/**` leitet dauerhaft auf
`/**` um, die Weiche entfällt.

## 8. Rust-Skizze der Ziele

Umgesetzt in `src/pages/app/routing.rs` und `params.rs` (Auszug):

```rust
pub enum AppRoute {
    #[target(index)] Home,
    #[target(rename = "albums")] Albums { #[target(query = "q")] search: Option<String>,
                                          #[target(query = "offline")] only_offline: Option<bool> },
    #[target(rename = "albums")] Album { id: String, #[target(nested)] view: AlbumRoute },
    Overview, Admin { #[target(nested)] page: AdminRoute }, Import, Sync, Presentation,
}
pub enum AlbumRoute {
    #[target(index)] Grid { #[target(params)] filter: FilterParams,
                            #[target(query = "select")] select: Option<IdList> },
    #[target(rename = "entry")] Entry { id: String, #[target(params)] filter: FilterParams,
                                        #[target(query = "info")] info: Option<bool> },
    Manage,
}
/// die Query des alten Clients, Namen unverändert
#[derive(Default, TargetParamSet)]
pub struct FilterParams { keywords: Option<KeywordList>, combine: Option<Combine>, from: Option<i64>,
                          until: Option<i64>, reduce: Option<u32>, media: Option<MediaKind> }
```

Zwei Varianten mit `rename = "albums"` (Liste und Album) funktionieren: der Router wählt nach Segmentzahl.
`index`-Einträge mit Query-Feldern funktionieren ebenfalls. Der Basispfad kommt aus `base`.

`KeywordList`, `IdList`, `Combine` und `MediaKind` sind kleine Typen mit `SimpleParameterValue`. Die eingebauten
`Box<[T]>`-Parameter schreiben wiederholte Namen (`keyword=a&keyword=b`), der alte Client erwartet Komma. Deshalb
eigene Typen. Jedes Element ist wie im alten Client einmal prozentcodiert (`encodeURI`), zusätzlich zur Codierung der
Adresse; `%2520` in einer Adresse des alten Clients ist ein Leerzeichen.

```rust
impl AppRoute {
    /// Ebene höher; None auf oberster Ebene
    pub fn parent(&self) -> Option<AppRoute> { /* Media → Grid(filter), Grid/Manage → List, Detail → Album, Admin-Unterseite → Admin */ }
}
```

Tests (13, alle grün): Rundlauf Adresse ↔ Route für jede Zeile aus §3, Filter und Auswahl, eine Adresse des alten
Clients Zeichen für Zeichen, unbekannte Adressen, `parent()`.

## 9. Reihenfolge

1. Yew und `patternfly-yew` auf die neuen Versionen, Fork als Abhängigkeit (**erledigt**).
2. Routing aus §8 mit Tests, `parent()` (**erledigt**; Filter und Auswahl sind noch nicht an die Oberfläche gebunden).
3. Anmeldefenster ohne Route (**erledigt** mit Google hinter der Provider-Schnittstelle, `/auth/callback/:provider` vorbereitet; Rückkehr per Weiterleitung fehlt, bis ein Provider sie braucht).
4. `/next` im Viewer, Weiche, Service Worker, Trunk-Basis, Umschalter (**erledigt**, im Browser mit einem Nachbau des Viewers geprüft; Test in der Dev-Umgebung steht aus).
5. Backend für mehrere Aussteller (§6) und ein zweiter Provider.
6. Oberfläche und Funktionen gemäss `ui-funktionen.md` §6.

## 10. Offen

- Welche Provider; Konten verknüpfen oder nicht (§6).
- Grenze für `select` in der Adresse (§4).
- Einheit von `tf`/`tu` im alten Client prüfen (§4).
- Datenbank- und Cache-Namen der beiden Clients (§7).
- Verhalten des Angular-Workers bei Navigationen nach `/next/` in der Dev-Umgebung mit bereits installiertem Worker (§7).
- Struktur der FNCH-Seiten (`/svps/...`) und ihre Adressen.
