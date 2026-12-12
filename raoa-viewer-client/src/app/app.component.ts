import {Component, OnDestroy, OnInit} from '@angular/core';
import {Router} from '@angular/router';
import {ToastController} from '@ionic/angular';
import {Subscription} from 'rxjs';
import {register} from 'swiper/element/bundle';
import {LoginService} from './service/login.service';

register();

@Component({
    selector: 'app-root',
    templateUrl: 'app.component.html',
    styleUrls: ['app.component.css']
})
export class AppComponent implements OnInit, OnDestroy {
    private unauthorizedSubscription: Subscription | undefined;

    constructor(private loginService: LoginService,
                private toastController: ToastController,
                private router: Router) {
        this.initializeApp();
    }


    initializeApp() {
    }

    ngOnInit() {
        // tell the user that the login expired instead of failing silently
        this.unauthorizedSubscription = this.loginService.unauthorized.subscribe(async () => {
            if (this.router.url.startsWith('/login')) {
                return;
            }
            const toast = await this.toastController.create({
                message: 'Die Anmeldung ist abgelaufen. Bitte neu anmelden.',
                color: 'warning',
                duration: 15000,
                buttons: [{
                    text: 'Anmelden',
                    handler: () => this.loginService.login(this.router.url)
                }]
            });
            await toast.present();
        });
    }

    ngOnDestroy() {
        this.unauthorizedSubscription?.unsubscribe();
    }
}
