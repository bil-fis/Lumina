import { ExtensionContext, window, workspace } from 'vscode';
import {
    LanguageClient,
    LanguageClientOptions,
    ServerOptions,
} from 'vscode-languageclient/node';

let client: LanguageClient | undefined;

export async function activate(_context: ExtensionContext): Promise<void> {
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
