import {Component, NgZone, OnDestroy, OnInit} from '@angular/core';
import {
    Album,
    AlbumEntry,
    CommitPhase,
    ImportCommitGQL,
    ImportCommitMutation,
    ImportCommitMutationVariables,
    ImportCreateAlbumGQL,
    ImportCreateAlbumMutation,
    ImportCreateAlbumMutationVariables,
    ImportedFile,
    ImportFile,
    ImportListAlbumGQL,
    ImportListAlbumQuery,
    ImportListAlbumQueryVariables,
    Maybe,
    PollCommitGQL,
    PollCommitQuery
} from '../generated/graphql';
import {ServerApiService} from '../service/server-api.service';
import {LoadingController, MenuController, ToastController} from '@ionic/angular';
import {HttpClient, HttpEvent, HttpEventType} from '@angular/common/http';
import {StorageService, UploadedFileEntry} from '../service/storage.service';
import {DataService} from '../service/data.service';
import {retry} from 'rxjs';
import pLimit from 'p-limit';
import {formatISO, parseISO} from 'date-fns';

interface UploadResult {
    byteCount: number;
    fileId: string;
    /** missing if no album matches the time of the photo */
    suggestedAlbum?: string;
}

interface ImportResult {
    file: FileSystemFileHandle;
    directory: FileSystemDirectoryHandle;
    createdEntry: (
        { __typename?: 'ImportedFile' }
        & Pick<ImportedFile, 'fileId'>
        & {
        albumEntry?: Maybe<(
            { __typename?: 'AlbumEntry' }
            & Pick<AlbumEntry, 'id'>
            & {
            album?: Maybe<(
                { __typename?: 'Album' }
                & Pick<Album, 'id' | 'name'>
                )>
        })>
    });
}


interface ImportStatisticsEntry {
    albumId: string;
    albumName: string;
    uploaded: number;
    submitted: number;
    committed: number;
    albumTime: number;
    runningCommits: Set<string>;
}


const uploadFileSuffix: Set<string> = new Set<string>(['jpg', 'nef', 'ts', 'mp4', 'mkv']);


const READ_PERMISSION: FileSystemHandlePermissionDescriptor = {mode: 'read'};
const DELETE_PERMISSION: FileSystemHandlePermissionDescriptor = {mode: 'readwrite'};

type ServerCommitState = {
    __typename?: 'CommitJob';
    currentPhase?: CommitPhase | null;
    currentStep?: number | null;
    totalStepCount?: number | null;
    album?: {
        __typename?: 'Album';
        id: string
    } | null
};

@Component({
    selector: 'app-import',
    templateUrl: './import.page.html',
    styleUrls: ['./import.page.scss'],
})
export class ImportPage implements OnInit, OnDestroy {

    public uploadOverallProgress = 0;
    public parentCandidates: string[] = [];
    public newAlbumParent = '';
    public newAlbumName = '';
    public newAlbumTimestamp = formatISO(new Date());
    public uploadFileProgress = new Map<string, number>();
    public importedFiles: ImportResult[] = [];
    public commitState: Map<string, ServerCommitState[]> = new Map<string, ServerCommitState[]>();

    public canImportFiles = window.showOpenFilePicker !== undefined;
    public uploadedStatisticsList: ImportStatisticsEntry[] = [];
    public pendingHiddenUploads = 0;
    public uploading = false;
    /** files of the last upload for which the server found no album */
    public filesWithoutAlbum: string[] = [];
    public canCreateAlbum = false;
    /** albums whose files are committed as soon as the upload is done (switch on the album, see the template) */
    public commitAfterUpload = new Set<string>();
    private statsRunning = false;
    private lastStatsUpdate = 0;
    private statsAgain = false;
    private refreshCommitTimer: number;
    private running = true;

    public setCommitAfterUpload(albumId: string, value: boolean) {
        if (value) {
            this.commitAfterUpload.add(albumId);
        } else {
            this.commitAfterUpload.delete(albumId);
        }
    }

    constructor(private importListAlbumGQL: ImportListAlbumGQL,
                private importCreateAlbumGQL: ImportCreateAlbumGQL,
                private pollCommitGQL: PollCommitGQL,
                private importCommitGQL: ImportCommitGQL,
                private serverApiService: ServerApiService,
                private httpClient: HttpClient,
                private toastController: ToastController,
                private loadingController: LoadingController,
                private menuController: MenuController,
                private storageService: StorageService,
                private dataService: DataService,
                private ngZone: NgZone) {
    }

    async ngOnInit() {
        const albumData = await this.serverApiService.query<ImportListAlbumQuery, ImportListAlbumQueryVariables>(
            this.importListAlbumGQL, {}
        );
        if (albumData?.listAlbums) {
            const parentPaths = new Set<string>();
            parentPaths.add('');
            for (const album of albumData.listAlbums) {
                const path = album.albumPath;
                if (path.length > 0) {
                    parentPaths.add(path.slice(0, path.length - 1).join('/'));
                }
            }
            parentPaths.forEach(v => this.parentCandidates.push(v));
            this.parentCandidates.sort((v1, v2) => v1.localeCompare(v2));
        }
        await this.updateUploadStats();
        try {
            this.canCreateAlbum = Boolean((await this.dataService.userPermission())?.canManageUsers);
        } catch (error) {
            // e.g. offline without stored permissions: the rest of the page must still work
            this.canCreateAlbum = false;
        }
        this.startRefreshCommit();
    }

    ngOnDestroy() {
        this.running = false;
        if (this.refreshCommitTimer !== undefined) {
            window.clearTimeout(this.refreshCommitTimer);
        }
    }

    private startRefreshCommit() {
        this.refreshCommitTimer = window.setTimeout(async () => {
            try {
                let polled = false;
                const commitState: Map<string, ServerCommitState[]> = new Map<string, ServerCommitState[]>();
                for (const entry of this.uploadedStatisticsList) {
                    const commitStates: ServerCommitState[] = [];
                    for (const id of entry.runningCommits) {
                        polled = true;
                        const result: PollCommitQuery = await this.serverApiService.query(this.pollCommitGQL, {id});
                        if (result.pollCommitState.currentPhase === CommitPhase.Done) {
                            const doneFiles = new Set<string>();
                            for (const file of result.pollCommitState.files) {
                                doneFiles.add(file.fileId);
                            }
                            const finishedFiles: UploadedFileEntry[] = [];
                            await this.storageService.processUploadedFiles(file => {
                                if (doneFiles.has(file.fileId)) {
                                    finishedFiles.push(file);
                                }
                            });
                            if (finishedFiles.length > 0) {
                                for (const finishedFile of finishedFiles) {
                                    finishedFile.commitEnqueued = undefined;
                                    finishedFile.committed = true;
                                }
                                await this.storageService.storeUploadedFileEntry(finishedFiles);
                                await this.updateUploadStats();
                            }
                        }
                        commitStates.push(result.pollCommitState);
                    }
                    commitState.set(entry.albumId, commitStates);
                }
                if (polled) {
                    await this.serverApiService.clear();
                }
                this.ngZone.run(() => {
                    this.commitState = commitState;
                });
            } finally {
                if (this.running) {
                    this.startRefreshCommit();
                }
            }
        }, 5000);
    }

    async selectDirectory() {
        const directoryHandle: FileSystemDirectoryHandle = await showDirectoryPicker();

        const wait = await this.loadingController.create({message: 'Analysiere', duration: 120000});
        await wait.present();
        try {
            this.ngZone.run(() => {
                this.uploading = true;
                this.filesWithoutAlbum = [];
            });
            await this.updateUploadStats();
            const filesToUpload: [FileSystemFileHandle, FileSystemDirectoryHandle][] = [];
            await this.processDirectory(directoryHandle, filesToUpload);
            let totalSize = 0;
            for (const item of filesToUpload) {
                totalSize += (await item[0].getFile()).size;
            }
            let uploadedSize = 0;
            const results: Promise<void>[] = [];
            const alreadyUploadedFiles: UploadedFileEntry[] = [];
            await this.storageService.processUploadedFiles(uploadedFile => {
                alreadyUploadedFiles.push(uploadedFile);
            });
            const identifiedFiles: File[] = [];
            for (const alreadyUploadedFile of alreadyUploadedFiles) {
                const granted = await alreadyUploadedFile.sourceDirectory.queryPermission(READ_PERMISSION) === 'granted';
                if (granted) {
                    const file = await alreadyUploadedFile.sourceFile.getFile();
                    identifiedFiles.push(file);
                }
            }
            await wait.dismiss();
            let pendingSize = 0;
            const limit = pLimit(3);
            nextFile: for (const item of filesToUpload) {
                const data = await item[0].getFile();
                for (const identifiedFile of identifiedFiles) {
                    if (identifiedFile.name === data.name &&
                        identifiedFile.size === data.size &&
                        identifiedFile.lastModified === data.lastModified) {
                        continue nextFile;
                    }
                }
                pendingSize += data.size;

                results.push(
                    limit(async () => {
                        this.ngZone.run(() => {
                            this.uploadFileProgress.set(item[0].name, 0);
                        });
                        const result = await new Promise<UploadResult>((resolve, reject) => {
                            this.httpClient.post(`/rest/import/${item[0].name}`, data, {
                                reportProgress: true,
                                observe: 'events'
                            }).pipe(retry(3))
                                .subscribe((event: HttpEvent<UploadResult>) => {
                                    switch (event.type) {
                                        case HttpEventType.Response:
                                            resolve(event.body);
                                            this.ngZone.run(() => {
                                                this.uploadFileProgress.delete(item[0].name);
                                            });
                                            break;
                                        case HttpEventType.UploadProgress:
                                            this.ngZone.run(() => {
                                                this.uploadFileProgress.set(item[0].name, event.loaded / event.total);
                                                this.uploadOverallProgress = (event.loaded + uploadedSize) / totalSize;
                                            });
                                            break;
                                    }
                                }, error => reject(error));
                        });
                        if (result && data.size === result.byteCount) {
                            const postProcess = async () => {
                                uploadedSize += data.size;
                                this.ngZone.run(() => this.uploadOverallProgress = uploadedSize / totalSize);
                                if (!result.suggestedAlbum) {
                                    // not stored: the next upload of this directory offers the file again, once an
                                    // album with a matching autoadd time exists
                                    this.ngZone.run(() => this.filesWithoutAlbum.push(data.name));
                                    return;
                                }
                                const filename = data.name;
                                const identifiedFile: UploadedFileEntry = {
                                    fileId: result.fileId,
                                    sourceDirectory: item[1],
                                    sourceFile: item[0],
                                    size: result.byteCount,
                                    committed: false,
                                    commitEnqueued: undefined,
                                    filename,
                                    suggestedAlbum: result.suggestedAlbum
                                };
                                await this.storageService.storeUploadedFileEntry([identifiedFile]);
                                // the album shows up as soon as its first file is assigned, the counters follow
                                await this.refreshUploadStats(result.suggestedAlbum);
                            };
                            return postProcess();
                        }
                        return Promise.resolve();

                    }));
            }
            await Promise.all(results);
            await this.updateUploadStats();
            this.ngZone.run(() => {
                this.uploadOverallProgress = 0;
                this.uploadFileProgress.clear();
            });
            await this.updateUploadStats();
            for (const albumData of this.uploadedStatisticsList) {
                if (this.commitAfterUpload.has(albumData.albumId)) {
                    await this.commit(albumData.albumId);
                }
            }
        } finally {
            this.ngZone.run(() => this.uploading = false);
            await wait.dismiss();
        }
    }

    /**
     * Updates the statistics during the upload: at once if the album is not shown yet, otherwise at most one run at a
     * time (the statistics read all stored uploads, so not once per file).
     */
    private async refreshUploadStats(albumId: string | undefined) {
        const known = albumId === undefined || this.uploadedStatisticsList.some(e => e.albumId === albumId);
        if (this.statsRunning) {
            this.statsAgain = true;
            return;
        }
        if (known && Date.now() - this.lastStatsUpdate < 3000) {
            return;
        }
        this.statsRunning = true;
        try {
            do {
                this.statsAgain = false;
                this.lastStatsUpdate = Date.now();
                await this.updateUploadStats();
            } while (this.statsAgain);
        } finally {
            this.statsRunning = false;
        }
    }

    private async updateUploadStats() {
        const allUploadedFiles: UploadedFileEntry[] = [];
        await this.storageService.processUploadedFiles(async statEntry => {
            allUploadedFiles.push(statEntry);
        });
        const statPerAlbum: Map<string, ImportStatisticsEntry> = new Map<string, ImportStatisticsEntry>();
        for (const uploadedFile of allUploadedFiles) {
            const albumId = uploadedFile.suggestedAlbum;
            if (albumId) {
                let statOfAlbum: ImportStatisticsEntry;
                if (statPerAlbum.has(albumId)) {
                    statOfAlbum = statPerAlbum.get(albumId);
                } else {
                    const albumData = await this.dataService.getAlbum(albumId);
                    statOfAlbum = {
                        albumId,
                        uploaded: 0,
                        committed: 0,
                        submitted: 0,
                        albumName: albumData.title,
                        albumTime: albumData.albumTime,
                        runningCommits: new Set<string>()
                    };
                    statPerAlbum.set(albumId, statOfAlbum);
                }

                if (uploadedFile.committed) {
                    statOfAlbum.committed += 1;
                } else {
                    const commitId = uploadedFile.commitEnqueued;
                    if (commitId !== undefined) {
                        statOfAlbum.runningCommits.add(commitId);
                        statOfAlbum.submitted += 1;
                    } else {
                        statOfAlbum.uploaded += 1;
                    }
                }
            }
        }


        this.ngZone.run(() => {
            this.uploadedStatisticsList = this.uploadedStatisticsList.flatMap(importStatisticsEntry => {
                const updatedStats = statPerAlbum.get(importStatisticsEntry.albumId);
                if (updatedStats) {
                    statPerAlbum.delete(importStatisticsEntry.albumId);
                    importStatisticsEntry.runningCommits = updatedStats.runningCommits;
                    importStatisticsEntry.uploaded = updatedStats.uploaded;
                    importStatisticsEntry.submitted = updatedStats.submitted;
                    importStatisticsEntry.committed = updatedStats.committed;
                    return [updatedStats];
                } else {
                    return [];
                }
            });
            for (const remainingStat of statPerAlbum.values()) {
                this.uploadedStatisticsList.push(remainingStat);
            }
        });
    }

    private async processDirectory(directory: FileSystemDirectoryHandle,
                                   filesToUpload: [FileSystemFileHandle, FileSystemDirectoryHandle][]) {
        for await (const [name, containingFile] of directory.entries()) {
            if (containingFile instanceof FileSystemDirectoryHandle) {
                await this.processDirectory(containingFile, filesToUpload);
            } else if (containingFile instanceof FileSystemFileHandle) {
                const lastPt = name.lastIndexOf('.');
                if (lastPt > 0) {
                    const suffix = name.substr(lastPt + 1).toLowerCase();
                    if (uploadFileSuffix.has(suffix)) {
                        filesToUpload.push([containingFile, directory]);
                    }
                }
            }
        }
    }


    public async createAlbum(): Promise<void> {
        const path: string[] = [];
        this.appendPath(this.newAlbumParent, path);
        this.appendPath(this.newAlbumName, path);
        if (path.length === 0) {
            return;
        }
        const autoadd = this.newAlbumTimestamp ? [formatISO(parseISO(this.newAlbumTimestamp))] : undefined;
        const result = await this.serverApiService.update<ImportCreateAlbumMutation, ImportCreateAlbumMutationVariables>(
            this.importCreateAlbumGQL, {path, autoadd}
        );
        // the server answers with null (and no error) if the user may not create albums
        const id = result?.createAlbum?.id;
        const toastElement = await this.toastController.create(id
            ? {message: 'Album ' + id + ' erstellt', duration: 5000}
            : {message: 'Das Album konnte nicht erstellt werden (fehlende Berechtigung?)', duration: 8000, color: 'danger'});
        await toastElement.present();
    }

    private appendPath(newComps: string, path: string[]) {
        newComps.split('/').map(e => e.trim()).filter(e => e.length > 0).forEach(v => path.push(v));
    }

    async deleteImportedFiles(): Promise<void> {
        for (const fileEntry of this.importedFiles) {
            await fileEntry.directory.removeEntry(fileEntry.file.name);
            const value = fileEntry.createdEntry.fileId;
            this.importedFiles = this.importedFiles.filter(entry => entry.createdEntry.fileId === value);
            // this.updateImportStats();
        }
    }

    async commit(albumId: string): Promise<boolean> {
        try {
            let takenSize = 0;
            const filesOfAlbum: UploadedFileEntry[] = [];
            await this.storageService.processUploadedFiles(uploadedFile => {
                if (uploadedFile.suggestedAlbum === albumId &&
                    !uploadedFile.committed &&
                    uploadedFile.commitEnqueued === undefined) {
                    filesOfAlbum.push(uploadedFile);
                }
            });
            const files: ImportFile[] = [];
            for (const uploadedFile of filesOfAlbum) {
                const size = uploadedFile.size;
                const nextSize = takenSize + size;
                files.push({fileId: uploadedFile.fileId, filename: uploadedFile.filename, size});
                takenSize = nextSize;
            }
            if (files.length === 0) {
                return false;
            }
            const wait = await this.loadingController.create({message: 'Commit', duration: 120000});
            await wait.present();
            try {
                const commitResult = await this.serverApiService.update<ImportCommitMutation, ImportCommitMutationVariables>(
                    this.importCommitGQL, {data: {albumId, files}}
                );
                const submittedFileIds: Set<string> = new Set<string>();
                for (const resultEntry of commitResult.enqueueCommit.files) {
                    submittedFileIds.add(resultEntry.fileId);
                }
                const commitJobId = commitResult.enqueueCommit.commitJobId;
                const committedFiles: UploadedFileEntry[] = [];
                for (const uploadedFileEntry of filesOfAlbum) {
                    if (submittedFileIds.has(uploadedFileEntry.fileId)) {
                        uploadedFileEntry.commitEnqueued = commitJobId;
                        committedFiles.push(uploadedFileEntry);
                    }
                }
                await this.storageService.storeUploadedFileEntry(committedFiles);
                await this.updateUploadStats();
                return true;
            } finally {
                await wait.dismiss();
            }
        } finally {
        }
    }

    async deleteCommitted(albumId: string) {
        const committedFiles: UploadedFileEntry[] = [];
        await this.storageService.processUploadedFiles(async statEntry => {
            if (albumId === statEntry.suggestedAlbum && statEntry.committed === true) {
                committedFiles.push(statEntry);
            }
        });


        try {
            const wait = await this.loadingController.create({message: 'Delete', duration: 20 * 60 * 1000});
            const doLoad = async (): Promise<void> => {
                await wait.present();
                const removedFiles: string[] = [];
                while (committedFiles.length > 0) {
                    const fileEntry = committedFiles.pop();
                    await fileEntry.sourceDirectory.removeEntry(fileEntry.sourceFile.name);
                    removedFiles.push(fileEntry.fileId);
                }
                await this.storageService.removeUploadedFiles(removedFiles);
                await wait.dismiss();
            };
            doLoad().finally(() => this.updateUploadStats())
                .catch(error => {
                    console.log(error);
                    this.toastController.create({message: 'Error: ' + error, duration: 10 * 1000})
                        .then(er => er.present());
                });
        } finally {
        }
    }


    public openNavigationMenu(): Promise<void> {
        return this.menuController.open('navigation').then();
    }


    public async cleanAllPendingUploads() {
        await this.storageService.removeAllUploadedFiles();
        await this.updateUploadStats();
    }
}
