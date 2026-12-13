import {Component, NgZone, OnInit} from '@angular/core';
import {ServerApiService} from '../service/server-api.service';
import {
    ListPendingRequestsGQL,
    LinkRequestToUserGQL, LinkRequestToUserMutation, LinkRequestToUserMutationVariables,
    ListPendingRequestsQuery, ListPendingRequestsQueryVariables,
    ListUsersToLinkGQL, ListUsersToLinkQuery, ListUsersToLinkQueryVariables,
    ManageUsersAcceptRequestGQL, ManageUsersAcceptRequestMutation, ManageUsersAcceptRequestMutationVariables,
    ManageUsersRemoveRequestGQL,
    RegistrationRequest
} from '../generated/graphql';
import {LoadingController, ToastController} from '@ionic/angular';
import {Location} from '@angular/common';
import {Router} from '@angular/router';


@Component({
    selector: 'app-process-pending-requests',
    templateUrl: './process-pending-requests.page.html',
    styleUrls: ['./process-pending-requests.page.scss'],
})
export class ProcessPendingRequestsPage implements OnInit {
    public pendingRequests: Array<RegistrationRequest>;
    /** the existing users a request can be linked to (a second login of the same person) */
    public users: Array<{ id: string, label: string }> = [];
    private selectedUsers = new Map<string, string>();

    constructor(private serverApiService: ServerApiService,
                private listPendingRequestsGQL: ListPendingRequestsGQL,
                private loadingController: LoadingController,
                private manageUsersAcceptRequestGQL: ManageUsersAcceptRequestGQL,
                private manageUsersRemoveRequestGQL: ManageUsersRemoveRequestGQL,
                private listUsersToLinkGQL: ListUsersToLinkGQL,
                private linkRequestToUserGQL: LinkRequestToUserGQL,
                private ngZone: NgZone,
                private toastController: ToastController,
                private location: Location,
                private router: Router
    ) {
    }

    async ngOnInit() {
        await this.reload();
    }

    private async reload() {
        const pendingRequests = await this.serverApiService.query<ListPendingRequestsQuery, ListPendingRequestsQueryVariables>(
            this.listPendingRequestsGQL, {}
        );
        const users = await this.serverApiService.query<ListUsersToLinkQuery, ListUsersToLinkQueryVariables>(
            this.listUsersToLinkGQL, {}
        );
        this.ngZone.run(() => {
            this.pendingRequests = pendingRequests.listPendingRequests;
            this.users = users.listUsers
                .map(user => ({
                    id: user.id,
                    label: (user.info?.name ?? user.id) + (user.info?.email ? ' (' + user.info.email + ')' : '')
                }))
                .sort((a, b) => a.label.localeCompare(b.label));
        });
    }

    private static requestKey(request: RegistrationRequest): string {
        return request.authenticationId.authority + '|' + request.authenticationId.id;
    }

    public selectedUser(request: RegistrationRequest): string | undefined {
        return this.selectedUsers.get(ProcessPendingRequestsPage.requestKey(request));
    }

    public selectUser(request: RegistrationRequest, userId: string) {
        this.selectedUsers.set(ProcessPendingRequestsPage.requestKey(request), userId);
    }

    /** Links the login of the request to an existing user instead of creating a new one. */
    async link(request: RegistrationRequest) {
        const userId = this.selectedUser(request);
        if (!userId) {
            return;
        }
        const loading = await this.loadingController.create({message: 'Ordne ' + request.data.name + ' zu'});
        await loading.present();
        let result: LinkRequestToUserMutation;
        try {
            result = await this.serverApiService.update<LinkRequestToUserMutation, LinkRequestToUserMutationVariables>(
                this.linkRequestToUserGQL, {...request.authenticationId, userId}
            );
        } finally {
            await loading.dismiss();
        }
        const error = result?.assignRequestToUser?.error;
        const messages = {
            NOT_ALLOWED: 'Keine Berechtigung',
            REQUEST_NOT_FOUND: 'Der Antrag existiert nicht mehr',
            USER_NOT_FOUND: 'Der Benutzer existiert nicht',
            ALREADY_ASSIGNED: 'Diese Anmeldung gehört schon einem Benutzer',
            NOT_ASSIGNED: 'Die Anmeldung gehört nicht zu diesem Benutzer',
            LAST_AUTHENTICATION: 'Die letzte Anmeldung eines Benutzers bleibt'
        };
        await (await this.toastController.create({
            message: error ? messages[error] ?? 'Fehler: ' + error : 'Anmeldung von ' + request.data.name + ' zugeordnet',
            duration: 10000
        })).present();
        await this.serverApiService.clear();
        await this.reload();
    }

    async accept(request: RegistrationRequest) {
        const loading = await this.loadingController.create({message: 'Akzeptiere Request von ' + request.data.name});
        await loading.present();
        const createdUser = await this.serverApiService.update<ManageUsersAcceptRequestMutation, ManageUsersAcceptRequestMutationVariables>(
            this.manageUsersAcceptRequestGQL, request.authenticationId
        );
        await loading.dismiss();
        await (await this.toastController.create({message: 'Request von ' + request.data.name + ' akzeptiert', duration: 10000}))
            .present();
        await this.serverApiService.clear();
        await this.router.navigate(['/manage-users', 'user', createdUser.createUser.id]);
    }

    async deny(request: RegistrationRequest) {
        const loading = await this.loadingController.create({message: 'Entferne Request von ' + request.data.name});
        await loading.present();
        await this.serverApiService.update(this.manageUsersRemoveRequestGQL, request.authenticationId);
        await loading.dismiss();
        await (await this.toastController.create({message: 'Request von ' + request.data.name + ' entfernt', duration: 10000}))
            .present();
        await this.serverApiService.clear();
        await this.reload();
    }
}
