import {Injectable, NgZone} from '@angular/core';
import {AppConfigService} from './app-config.service';
import {LoginProvider} from '../interfaces/app-config';
import {Router} from '@angular/router';
import {Location, LocationStrategy} from '@angular/common';
import {AuthConfig, OAuthService} from 'angular-oauth2-oidc';
import {JwksValidationHandler} from 'angular-oauth2-oidc-jwks';
import {Observable, Subject, Subscriber} from 'rxjs';
import {share, throttleTime} from 'rxjs/operators';
import * as Sentry from '@sentry/angular-ivy';

interface CachedAuth {
    auth: any;
}

interface GoogleTokenContent {
    iss: string;
    azp: string;
    aud: string;
    sub: string;
    hd: string;
    email: string;
    email_verified: boolean;
    at_hash: string;
    nonce: string;
    name: string;
    picture: string;
    given_name: string;
    family_name: string;
    locale: string;
    iat: number;
    exp: number;
    jti: string;
}

interface JwtTokenContent {
    name: string;
    email: string;
    picture: string;
}


const PROVIDER_KEY = 'raoa.loginProvider';

@Injectable({
    providedIn: 'root'
})
export class LoginService {

    public readonly loginObservable: Observable<JwtTokenContent>;
    private readonly unauthorizedSubject = new Subject<void>();
    /** fires (at most once a minute) when the server rejected a request because the login is missing or expired */
    public readonly unauthorized: Observable<void> = this.unauthorizedSubject.pipe(throttleTime(60 * 1000));
    private loginSubscribe: Subscriber<JwtTokenContent>;

    constructor(private configService: AppConfigService,
                private router: Router,
                private location: Location,
                private ngZone: NgZone,
                private locationStrategy: LocationStrategy,
                private oAuthService: OAuthService
    ) {
        this.loginObservable = new Observable<JwtTokenContent>(subscribe => {
            this.loginSubscribe = subscribe;
        }).pipe(share());

        // this.oAuthService.events.subscribe(event => console.log(event));
    }

    /** the identity providers to choose from (Google alone at a server without a list) */
    public async providers(): Promise<LoginProvider[]> {
        const config = await this.configService.loadAppConfig();
        if (config.loginProviders && config.loginProviders.length > 0) {
            return config.loginProviders;
        }
        return [{id: 'google', title: 'Google', issuer: 'https://accounts.google.com', clientId: config.googleClientId}];
    }

    /** Starts the login at the chosen provider. The choice is remembered, the redirect comes back to a fresh page. */
    public async login(redirectTarget?: string, providerId?: string) {
        if (providerId) {
            window.localStorage.setItem(PROVIDER_KEY, providerId);
        }
        await this.configure(await this.selectedProvider());
        await this.oAuthService.loadDiscoveryDocument();
        this.oAuthService.initCodeFlow(redirectTarget);
        // this.oAuthService.initLoginFlow(redirectTarget);
    }

    private async selectedProvider(): Promise<LoginProvider> {
        const providers = await this.providers();
        const stored = window.localStorage.getItem(PROVIDER_KEY);
        return providers.find(p => p.id === stored) ?? providers[0];
    }

    public async initoAuth() {
        // console.log('init oAuth');
        await this.configure(await this.selectedProvider());
        return await this.tryLogin();
    }

    private configure(provider: LoginProvider) {
        const clientId = provider.clientId;
        const google = provider.id === 'google';
        const authCodeFlowConfig: AuthConfig = {
            // Url of the Identity Provider
            issuer: provider.issuer,

            // URL of the SPA to redirect the user to after login
            redirectUri: window.location.origin + '/login',

            // The SPA's id. The SPA is registerd with this id at the auth-server
            // clientId: 'server.code',
            clientId,

            // Just needed if your auth server demands a secret. In general, this
            // is a sign that the auth server is not configured with SPAs in mind
            // and it might not enforce further best practices vital for security
            // such applications.
            // dummyClientSecret: 'secret',

            // Google gets the hybrid flow as always; other providers (OIDC standard) only know the code flow with PKCE
            responseType: google ? 'token id_token code' : 'code',

            // set the scope for the permissions the client should request
            // The first four are defined by OIDC.
            // Important: Request offline_access to get a refresh token
            // The api scope is a usecase specific one
            scope: 'openid profile email',

            strictDiscoveryDocumentValidation: false,

            showDebugInformation: false,
            sessionChecksEnabled: false,

            // only Google knows these two
            customQueryParams: google ? {
                access_type: 'offline', prompt: 'consent'
            } : {}
        };
        this.oAuthService.configure(authCodeFlowConfig);
        this.oAuthService.tokenValidationHandler = new JwksValidationHandler();
    }

    private async tryLogin() {
        let state;
        await this.oAuthService.loadDiscoveryDocumentAndTryLogin({
            onTokenReceived: context => {
                const jwtContent = this.auth();
                Sentry.setUser({email: jwtContent.email, username: jwtContent.name});
                if (jwtContent && this.loginSubscribe) {
                    this.loginSubscribe.next(jwtContent);
                }
                // this.oAuthService.setupAutomaticSilentRefresh();
                state = context.state;
                // console.debug('logged in');
                // console.debug(context);
                // console.debug(state);
            }
        });
        return state;
    }


    public auth(): JwtTokenContent | undefined {
        const identityClaims = this.oAuthService.getIdentityClaims() as GoogleTokenContent;
        if (!identityClaims) {
            return undefined;
        }

        return {email: identityClaims.email, name: identityClaims.name, picture: identityClaims.picture};
    }


    public notifyUnauthorized(): void {
        this.unauthorizedSubject.next();
    }

    public async hasValidToken(): Promise<boolean> {
        const accessTokenExpiration = this.oAuthService.getAccessTokenExpiration();
        if (accessTokenExpiration === null || accessTokenExpiration < Date.now()) {
            return false;
        }
        if (this.oAuthService.hasValidAccessToken()) {
            return true;
        }

        return this.oAuthService.hasValidIdToken() && accessTokenExpiration > Date.now();
    }

    public currentValidToken(): string | null {
        return this.oAuthService.getIdToken();
    }


    /** Forgets the stored tokens without leaving the page (no redirect to the logout page of the provider). */
    public discardLogin(): void {
        this.oAuthService.logOut(true);
    }

    public async logout(): Promise<void> {
        this.oAuthService.logOut();
    }

    public async userName(): Promise<string> {
        if (await this.hasValidToken()) {
            const jwtTokenContent: JwtTokenContent = this.auth();
            return jwtTokenContent?.name;
        } else {
            return null;
        }
    }

    public async userMail(): Promise<string> {
        if (await this.hasValidToken()) {
            return this.auth()?.email;
        } else {
            return null;
        }
    }

    public async userPicture(): Promise<string> {
        if (await this.hasValidToken()) {
            return this.auth()?.picture;
        } else {
            return null;
        }
    }
}
