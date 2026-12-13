# Entwurf: Routing, Umschaltung und Anmeldung des neuen Clients (`/next`)

Stand: Entwurf, nichts davon ist gebaut oder kompiliert. Grundlage: Code des Angular-Clients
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

1. **Pfade des alten Clients bleiben gültig.** Wo eine Seite weiterbesteht, gilt derselbe Pfad unter `/next`. Links, die
   heute per Mail oder Chat verteilt sind (`/album/:id/media/:m`), funktionieren nach dem Abschalten des alten Clients
   weiter. Die Umschaltung ist dadurch fast nur ein Präfixwechsel.
2. **Die Query-Namen des alten Clients bleiben.** Der Angular-Client legt seinen Filter schon in die URL
   (`keyword`, `c`, `tf`, `tu`, `tr`, `t`, siehe §4). Der neue Client liest und schreibt genau diese Namen. Dann
   überlebt der Filter auch das Umschalten.
3. **Der Router kennt `/next` nicht.** Der Basispfad kommt über die Router-Eigenschaft `base` (oder `<base href>`), die
   `Target`-Enums enthalten ihn nicht. Beim Abschalten des alten Clients wird die Basis leer.
4. **Es gibt keine Login-Route.** Ist die Sitzung abgelaufen, liegt das Anmeldefenster über der aktuellen Seite
   (siehe §5). Die Adresse und der Verlauf ändern sich dabei nicht.
5. **„Aufwärts“ folgt dem Routenbaum**, nicht dem Browser-Verlauf.

## 3. Adressen

Basis: `/next` (später leer). Spalte „alt“ ist die Adresse im Angular-Client.

| Neu | Seite | Alt | Rolle |
|---|---|---|---|
| `/` | leitet auf `/album` | `/` | alle |
| `/album` | Albumliste (`?q=`, `?offline`) | `/album` | registriert |
| `/album/:id` | Foto-Raster mit Filter | `/album/:id` | registriert |
| `/album/:id/media/:entry` | Einzelansicht | `/album/:id/media/:m` | registriert |
| `/album/:id/manage` | Album verwalten | `/album/:id/manage` | Admin |
| `/overview` | Übersicht | `/welcome` | angemeldet |
| `/admin` | Verwaltung (Einstieg) | – (neu) | Admin |
| `/admin/requests` | Anträge | `/process-pending-requests` | Admin |
| `/admin/users`, `/admin/users/:id` | Nutzer | `/manage-users`, `/manage-users/user/:id` | Admin |
| `/admin/groups`, `/admin/groups/:id` | Gruppen | `/manage-teams`, `/manage-teams/:id` | Admin |
| `/import` | Import | `/import` | Editor |
| `/sync` | Sync-Skript | `/sync` | Admin |
| `/presentation` | Präsentationsfenster | `/presentation` | registriert |
| `/svps/competition/:id`, `…/day/:d`, `…/startlist/:id` | FNCH | gleich | registriert |
| `/auth/callback` | Rückkehr vom Provider (keine Seite) | `/login` | – |

Umbenannt sind nur Seiten, deren Struktur sich ändert (Übersicht, Verwaltung). Die alten Adressen bleiben als
**Aliase**: Beim Start prüft eine Funktion `canonicalize(pfad, query)` die Adresse vor dem Router und schreibt sie mit
`replaceState` um (`/welcome` zu `/overview` und so weiter). So bleiben alte Links auch nach dem Abschalten gültig.

Eine Adresse, die nicht passt, landet nicht stumm in der Albumliste: Der Router zeigt eine Seite „Adresse unbekannt“
mit Weg zur Albumliste. (Der Rust-Client fällt heute auf den Standard zurück.)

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
| `info` | Einzelansicht | Detailpanel offen (am Handy) |
| `q`, `offline` | Albumliste | Suche, nur Offline-Alben |

Der Tagesfilter des Prototyps ist kein eigener Parameter, sondern ein Zeitraum `tf`/`tu`. Die Einzelansicht trägt die
Filterparameter weiter, damit Vor und Zurück im selben Ausschnitt bleiben und „Aufwärts“ den Filter wiederherstellt.

Grenze: Eine Auswahl von Tausenden Einträgen passt nicht in eine Adresse. Vorschlag: `select` nimmt höchstens 50
Einträge auf. Grössere Auswahlen bleiben im `history.state` (überlebt Neuladen, aber keinen geteilten Link). Die
Grenze ist noch offen.

## 5. Verlauf und Anmeldung

### Verlauf (push oder replace)

| Aktion | Verlauf |
|---|---|
| Seite öffnen (Album, Einzelansicht, Verwaltung), „Aufwärts“, Navigationspunkt | push |
| Filter ändern, Auswahl ändern, Suchtext, Info-Panel | replace |
| Vor oder Zurück im Einzelbild | replace (Zurück führt aus dem Album, nicht durch 20 Bilder) |
| `canonicalize` (alte Adresse) und Rückkehr vom Provider | replace |

„Aufwärts“ steht in der Kopfzeile (am Handy als Pfeil, am Desktop als Brotkrumen). Es nimmt `AppRoute::parent()`:
Einzelansicht zum Raster mit dem gleichen Filter, Raster zur Albumliste, Antrag zur Verwaltung.

### Das Problem im alten Client [Vermutung aus dem Code]

Der Guard (`auth-guard.service.ts`) schickt bei ungültigem Token auf `/login?target=…`. Nach der Anmeldung zeigt
`login.page.ts` das Ziel mit `skipLocationChange: true`. Die Adresse bleibt `/login`, und der Verlauf enthält
Login oder Google an der Stelle, wo das Ziel stehen sollte. „Zurück“ führt dann zum Login.

### Ablauf im neuen Client

```
Token ungültig oder fehlt
  → Seite bleibt, Adresse bleibt
  → Anmeldefenster mit den Providern aus /config über der Seite
  → Provider wählen: state (Nonce) + Ziel-URL in sessionStorage, Weiterleitung
  → Provider schickt zurück auf  /next/auth/callback?code=…&state=…
  → Code gegen Token tauschen (PKCE), Token speichern
  → history.replaceState auf die gemerkte Ziel-URL  → Seite lädt dort neu
```

Das Ziel steht nicht in der Rückkehradresse, sondern wird über die `state`-Nonce in `sessionStorage` gefunden. So
bleibt die Adresse am Provider kurz, und es lässt sich nichts über sie einschleusen. Die Rückkehradresse ist je
Provider fest zu registrieren: `/next/auth/callback` heute, später `/auth/callback`. Beide eintragen, solange beide
Clients leben (der alte Client nutzt `/login`).

Ein Token läuft im laufenden Betrieb ab: Das Fenster erscheint, sobald eine Abfrage mit 401 antwortet oder die
Gültigkeit abläuft. Nicht gespeicherte Änderungen (Stichworte) liegen lokal und gehen dabei nicht verloren.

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

**Weiche:** Beide Einstiegsseiten (`index.html` alt, `index-yew.html` neu) enthalten vor allem anderen ein kleines
Skript:

```
alt:  wenn raoa.ui == "next"      → location.replace("/next" + pfad + query + hash)
neu:  wenn raoa.ui == "classic"   → location.replace(pfadOhnePrefix + query + hash)
```

Für Pfade und Query ist die Abbildung die Identität (§2), nur die Aliase aus §3 laufen rückwärts
(`/overview` zu `/welcome`, `/admin/users/:id` zu `/manage-users/user/:id`, …). Das Gegenstück zu `canonicalize` ist
ein kleiner `toClassic(pfad)` im neuen Client.

**Bedienung:** Ein Eintrag „Oberfläche: klassisch / neu“ in der Übersicht beider Clients setzt den Wert und lädt die
gleiche Seite im anderen Client. Zum Ausprobieren ohne Menü reicht `?ui=classic` oder `?ui=next` an einer Adresse
(wird gelesen, gespeichert und entfernt).

**Standard ohne Wahl:** Der Viewer hat schon einen Schalter, `viewerProperties.isNewUi()` in `ViewController`. Heute
wählt er serverweit zwischen `index.html` und `index-yew.html`. Neu bestimmt er nur noch den Standard für Anwender
ohne gespeicherten Wert (der Controller schreibt ihn als `<meta name="default-ui">` in die Weiche). Zum Abschalten des
alten Clients wird der Standard `next` und später der alte Client entfernt.

**Viewer:**

- `ViewController.index()` liefert `index-yew.html` auch für `/next/**` (heute fehlt `/albums` in der Pfadliste, ein
  Neuladen dort läuft ins Leere). Spring-Muster: `/next/**` als Weiterleitung auf die Datei, Ressourcen
  (`.wasm`, `.js`) davon ausgenommen.
- Trunk: `public_url = "/next/"` statt `"/"`.

**Service Worker und Manifest:** Beide Clients registrieren heute einen Worker mit Geltungsbereich `/`
(Angular `ngsw`, Rust `sw-yew.js`). Ein Ursprung kann pro Bereich nur einen haben. Der neue Worker liegt unter
`/next/` (Datei `/next/sw.js`, Bereich `/next/`) und das Manifest bekommt `start_url` und `scope` `/next/`. Der
Browser ordnet jede Seite dem Worker mit dem längsten passenden Bereich zu: `/next/…` bekommt den neuen, alles andere
den alten. Zu prüfen: Der Angular-Worker darf Navigationen nach `/next/…` nicht auf seine `index.html` umleiten
(Seiten unter `/next/` gehören dem neuen Worker, aber die erste Navigation läuft über den Worker, der den Bereich
`/` hat, falls noch keiner unter `/next/` registriert ist).

**Daten im Browser:** Beide Clients nutzen IndexedDB und die Cache API auf demselben Ursprung. Die Namen der
Datenbanken und Caches müssen verschieden sein, sonst überschreiben sie sich. Ich habe die Namen nicht verglichen.
Ob beide den Offline-Bestand teilen sollen, ist offen (ein gemeinsamer Bestand spart Platz, bindet aber die
Datenformate aneinander).

**Abschalten des alten Clients:** `Router base` leeren, Trunk `public_url = "/"`, `/next/**` leitet dauerhaft auf
`/**` um, die Weiche entfällt, Aliase aus §3 bleiben.

## 8. Rust-Skizze der Ziele

Syntax nach den Tests des Forks (`tests/example1.rs`, `yew-nested-router-macros/src/test.rs`): `rename`, `index`,
`nested`, `default`, `query`, `params`. Nicht kompiliert. Ob ein `index`-Eintrag Felder tragen darf, ist
ungetestet. Der Basispfad kommt aus `base`.

```rust
use yew_nested_router::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum AppRoute {
    #[target(index)]
    Home,
    Album { #[target(nested, default)] view: AlbumsRoute },
    Overview,
    Admin { #[target(nested, default)] page: AdminRoute },
    Import,
    Sync,
    Presentation,
    Svps { #[target(nested)] view: SvpsRoute },
    Auth { #[target(nested)] step: AuthRoute },
}

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum AlbumsRoute {
    #[target(index)]
    List {
        #[target(query = "q")] search: Option<String>,
        #[target(query = "offline")] only_offline: Option<bool>,
    },
    Detail {
        id: String,
        #[target(nested, default)] view: AlbumRoute,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum AlbumRoute {
    #[target(index)]
    Grid {
        #[target(params)] filter: FilterParams,
        #[target(query = "select")] select: Option<IdList>,
    },
    Media {
        entry: String,
        #[target(params)] filter: FilterParams,
        #[target(query = "info")] info: Option<bool>,
    },
    Manage,
}

/// die Query des alten Clients, Namen unverändert
#[derive(Clone, Debug, Default, PartialEq, Eq, TargetParamSet)]
pub struct FilterParams {
    #[target(query = "keyword")] keywords: Option<KeywordList>, // kommagetrennt, wie bisher
    #[target(query = "c")]       combine: Option<Combine>,      // a | o
    #[target(query = "tf")]      from: Option<i64>,
    #[target(query = "tu")]      until: Option<i64>,
    #[target(query = "tr")]      reduce: Option<u32>,
    #[target(query = "t")]       media: Option<MediaKind>,      // p | v
}
```

`KeywordList`, `IdList`, `Combine` und `MediaKind` sind kleine Typen mit `SimpleParameterValue`. Die eingebauten
`Box<[T]>`-Parameter schreiben wiederholte Namen (`keyword=a&keyword=b`), der alte Client erwartet Komma. Deshalb
eigener Typ.

```rust
impl AppRoute {
    /// Ebene höher; None auf oberster Ebene
    pub fn parent(&self) -> Option<AppRoute> { /* Media → Grid(filter), Grid/Manage → List, Detail → Album, Admin-Unterseite → Admin */ }
}
```

Tests (wie in `routing.rs` schon vorhanden): Rundlauf `parse_path(render_path(x)) == x` für jede Zeile aus §3, die
Query-Namen aus §4 Zeichen für Zeichen gegen Beispieladressen des alten Clients, `parent()` für jede Seite,
`canonicalize` für jeden Alias.

## 9. Reihenfolge

1. Yew und `patternfly-yew` auf die neuen Versionen, Fork als Abhängigkeit (nur Abhängigkeiten und Rahmen).
2. Routing aus §8 mit den Tests aus §8, Aliase, `parent()`.
3. Anmeldefenster ohne Route und Rückkehr (zuerst mit Google, hinter der Provider-Schnittstelle).
4. `/next` im Viewer, Weiche, Service Worker, Trunk-Basis, Umschalter.
5. Backend für mehrere Aussteller (§6) und ein zweiter Provider.
6. Oberfläche und Funktionen gemäss `ui-funktionen.md` §6.

## 10. Offen

- Welche Provider; Konten verknüpfen oder nicht (§6).
- Grenze für `select` in der Adresse (§4).
- Einheit von `tf`/`tu` im alten Client prüfen (§4).
- Datenbank- und Cache-Namen der beiden Clients (§7).
- Verhalten des Angular-Workers bei Navigationen nach `/next/` (§7).
- Ob `index`-Einträge mit Query-Feldern im Fork funktionieren (§8).
