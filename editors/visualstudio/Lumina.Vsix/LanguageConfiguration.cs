using System.ComponentModel.Composition;
using Microsoft.VisualStudio.Utilities;

namespace Lumina.Vsix
{
    internal static class LuminaContentType
    {
        public const string Name = "lumina";
    }

    /// <summary>Associates <c>.lu</c> files with the Lumina content type.</summary>
    [Export(typeof(FileExtensionToContentTypeDefinition))]
    [FileExtension(".lu")]
    [ContentType(LuminaContentType.Name)]
    internal static class LuminaFileExtensionDefinition
    {
    }

    /// <summary>Opens <c>.mproj</c> project files in Visual Studio's XML editor.</summary>
    [Export(typeof(FileExtensionToContentTypeDefinition))]
    [FileExtension(".mproj")]
    [ContentType("XML")]
    internal static class LuminaProjectFileExtensionDefinition
    {
    }
}
