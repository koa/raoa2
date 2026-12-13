import {Component, OnDestroy, OnInit} from '@angular/core';
import {LoginService} from '../service/login.service';
import {Subscription} from 'rxjs';
import {ActivatedRoute, Router} from '@angular/router';
import {MenuController} from '@ionic/angular';
import {LoginProvider} from '../interfaces/app-config';


@Component({
    selector: 'app-login',
    templateUrl: './login.page.html',
    styleUrls: ['./login.page.scss'],
})
export class LoginPage implements OnInit, OnDestroy {
    public message: string;
    public loginError: string | undefined;
    public providers: LoginProvider[] = [];
    public serverUnavailable = false;
    /** which side does not answer: our own server or google (the discovery document of the login) */
    public unavailableIsGoogle = false;
    private retryTimer: number | undefined;
    private redirectTarget: string | undefined;
    private routerSubscription: Subscription;

    constructor(private loginService: LoginService,
                private activatedRoute: ActivatedRoute,
                private router: Router,
                private menuController: MenuController
    ) {
    }

    async ngOnInit(): Promise<void> {
        this.routerSubscription = this.activatedRoute.queryParamMap.subscribe(params => {
            this.redirectTarget = params.get('target');
        });
        await this.initLogin();
    }

    public async initLogin(): Promise<void> {
        if (this.retryTimer !== undefined) {
            window.clearTimeout(this.retryTimer);
            this.retryTimer = undefined;
        }
        let redirectTarget: string | undefined;
        try {
            this.providers = await this.loginService.providers();
            redirectTarget = await this.loginService.initoAuth();
            this.serverUnavailable = false;
        } catch (error) {
            if (!navigator.onLine) {
                // offline the app works with the stored data, no login is needed (see the guards)
                await this.router.navigate([this.redirectTarget || '/album']);
                return;
            }
            if ((error as { type?: string })?.type === 'code_error') {
                // the provider sent the user back with an error (query parameters of the address): not a server
                // problem, so no retry; show the reason and remove the parameters, otherwise a reload repeats it
                const params = (error as { params?: { error?: string, error_description?: string } }).params ?? {};
                console.error('The login provider answered with an error', error);
                this.serverUnavailable = false;
                this.loginError = 'Der Anbieter hat die Anmeldung abgelehnt: ' + (params.error_description ?? params.error ?? 'unbekannter Fehler');
                await this.router.navigate([], {
                    queryParams: {error: null, error_description: null, iss: null, state: null, code: null},
                    queryParamsHandling: 'merge',
                    replaceUrl: true
                });
                return;
            }
            // without the server configuration the google login cannot work: say so and ask again later
            console.error('Cannot load login configuration', error);
            this.serverUnavailable = true;
            const failedUrl: string = (error as { url?: string })?.url ?? '';
            this.unavailableIsGoogle = /^https?:\/\//.test(failedUrl) && !failedUrl.startsWith(window.location.origin);
            this.retryTimer = window.setTimeout(() => this.initLogin(), 10000);
            return;
        }
        setTimeout(async () => {
            if (redirectTarget) {
                this.redirectTarget = redirectTarget;
                const urlTree = this.router.parseUrl(redirectTarget);
                await this.router.navigateByUrl(urlTree, {skipLocationChange: true, replaceUrl: true});
            } else if (!navigator.onLine || await this.loginService.hasValidToken()) {
                await this.router.navigate([this.redirectTarget || '/album']);
            }
        }, 500);
    }

    ngOnDestroy(): void {
        this.routerSubscription?.unsubscribe();
        if (this.retryTimer !== undefined) {
            window.clearTimeout(this.retryTimer);
        }
    }

    async login(providerId: string) {
        this.loginError = undefined;
        try {
            await this.loginService.login(this.redirectTarget, providerId);
        } catch (error) {
            // the library logs nothing by default: show why the provider did not answer
            console.error('Login with ' + providerId + ' failed', error);
            this.loginError = LoginPage.describe(error);
        }
    }

    private static describe(error: any): string {
        if (error === 'discovery_document_validation_error') {
            return 'Die Konfiguration des Anbieters passt nicht (der Aussteller im Discovery-Dokument weicht von der ' +
                'konfigurierten Adresse ab oder eine Adresse ist ungültig).';
        }
        if (error?.status === 0) {
            return 'Der Anbieter ist nicht erreichbar oder erlaubt den Zugriff vom Browser nicht (CORS).';
        }
        return typeof error === 'string' ? error : (error?.message ?? JSON.stringify(error));
    }

    public openNavigationMenu(): Promise<void> {
        return this.menuController.open('navigation').then();
    }
}
