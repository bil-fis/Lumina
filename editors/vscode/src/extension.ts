import {
    ExtensionContext,
    TextDocumentContentProvider,
    Uri,
    window,
    workspace,
} from 'vscode';
import {
    LanguageClient,
    LanguageClientOptions,
    ServerOptions,
} from 'vscode-languageclient/node';

let client: LanguageClient | undefined;

const STDLIB_SCHEME = 'lumina-stdlib';

/**
 * Serves `lumina-stdlib:///System/Console.lu` documents from the stdlib sources
 * on disk, so "go to definition" on stdlib symbols opens readable source.
 */
class StdlibContentProvider implements TextDocumentContentProvider {
    async provideTextDocumentContent(uri: Uri): Promise<string> {
        const relative = uri.path.replace(/^\/+/, '');
        for (const root of stdlibRoots()) {
            const file = Uri.joinPath(root, ...relative.split('/'));
            try {
                const document = await workspace.openTextDocument(file);
                return document.getText();
            } catch {
                // Try the next candidate root.
            }
        }
        return (
            `// Lumina stdlib source not found: ${relative}\n` +
            '// Set "lumina.stdlibPath" to the directory that contains the stdlib folder.'
        );
    }
}

function stdlibRoots(): Uri[] {
    const roots: Uri[] = [];
    const configured = workspace
        .getConfiguration('lumina')
        .get<string>('stdlibPath', '')
        .trim();
    if (configured) {
        roots.push(Uri.file(configured));
    }
    for (const folder of workspace.workspaceFolders ?? []) {
        roots.push(Uri.joinPath(folder.uri, 'stdlib'));
    }
    const server = workspace
        .getConfiguration('lumina')
        .get<string>('languageServer.path', '')
        .trim();
    if (server) {
        const directory = Uri.file(directoryOf(server));
        roots.push(Uri.joinPath(directory, 'stdlib'));
        roots.push(Uri.joinPath(directory, '..', '..', 'stdlib'));
    }
    return roots;
}

function directoryOf(file: string): string {
    const index = Math.max(file.lastIndexOf('/'), file.lastIndexOf('\\'));
    return index > 0 ? file.slice(0, index) : file;
}

export async function activate(context: ExtensionContext): Promise<void> {
    context.subscriptions.push(
        workspace.registerTextDocumentContentProvider(
            STDLIB_SCHEME,
            new StdlibContentProvider(),
        ),
    );

    const configured = workspace
        .getConfiguration('lumina')
        .get<string>('languageServer.path', '')
        .trim();
    const command = configured || 'lumina-lsp';
    const serverOptions: ServerOptions = {
        run: { command },
        debug: { command },
    };
    const clientOptions: LanguageClientOptions = {
        documentSelector: [{ scheme: 'file', language: 'lumina' }],
    };

    const languageClient = new LanguageClient(
        'lumina-lsp',
        'Lumina Language Server',
        serverOptions,
        clientOptions,
    );
    client = languageClient;

    try {
        await languageClient.start();
    } catch (error) {
        client = undefined;
        const message = error instanceof Error ? error.message : String(error);
        void window.showErrorMessage(
            `Lumina language server failed to start: ${message}. ` +
                'Build lumina-lsp or configure lumina.languageServer.path.',
        );
    }
}

export function deactivate(): Thenable<void> | undefined {
    const languageClient = client;
    client = undefined;
    return languageClient?.stop();
}
