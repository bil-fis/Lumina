#nullable enable
using System;
using System.Collections.Generic;
using System.ComponentModel.Composition;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.VisualStudio.LanguageServer.Client;
using Microsoft.VisualStudio.Threading;
using Microsoft.VisualStudio.Utilities;

namespace Lumina.Vsix.LSP
{
    /// <summary>Launches <c>lumina-lsp</c> for files with the Lumina content type.</summary>
    [Export(typeof(ILanguageClient))]
    [ContentType("lumina")]
    internal sealed class LuminaLanguageClient : ILanguageClient
    {
        public string Name => "Lumina Language Server";

        public IEnumerable<string> ConfigurationSections => new[] { "lumina" };

        public object? InitializationOptions => null;

        public IEnumerable<string> FilesToWatch => new[] { "**/*.lu", "**/*.mproj" };

        public bool ShowNotificationOnInitializeFailed => true;

#pragma warning disable CS0067 // MEF event consumed by the VS language client host
        public event AsyncEventHandler<EventArgs>? StartAsync;

        public event AsyncEventHandler<EventArgs>? StopAsync;
#pragma warning restore CS0067

        public Task OnLoadedAsync()
        {
            return StartAsync != null
                ? StartAsync.InvokeAsync(this, EventArgs.Empty)
                : Task.CompletedTask;
        }

        public Task OnServerInitializedAsync()
        {
            return Task.CompletedTask;
        }

        public Task<InitializationFailureContext?> OnServerInitializeFailedAsync(ILanguageClientInitializationInfo initializationInfo)
        {
            return Task.FromResult<InitializationFailureContext?>(null);
        }

        public async Task<Connection?> ActivateAsync(CancellationToken token)
        {
            string serverPath = Environment.GetEnvironmentVariable("LUMINA_LSP_PATH");
            if (string.IsNullOrEmpty(serverPath))
            {
                serverPath = "lumina-lsp";
            }

            var info = new ProcessStartInfo
            {
                FileName = serverPath,
                Arguments = "--stdio",
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                UseShellExecute = false,
                CreateNoWindow = true
            };

            var process = new Process { StartInfo = info };
            if (!process.Start())
            {
                throw new IOException("Failed to start Lumina language server: " + serverPath);
            }

            await Task.Yield();
            return new Connection(process.StandardOutput.BaseStream, process.StandardInput.BaseStream);
        }
    }
}
