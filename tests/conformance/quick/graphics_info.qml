import QtQuick

Item {
    Component.onCompleted: {
        console.log(GraphicsInfo.Unknown, GraphicsInfo.Software, GraphicsInfo.OpenVG, GraphicsInfo.OpenGL, GraphicsInfo.Vulkan, GraphicsInfo.Metal, GraphicsInfo.Null);
        console.log(GraphicsInfo.OpenGLRhi, GraphicsInfo.VulkanRhi, GraphicsInfo.MetalRhi, GraphicsInfo.NullRhi, GraphicsInfo.Direct3D12);
        console.log(GraphicsInfo.RhiShader, GraphicsInfo.RuntimeCompilation, GraphicsInfo.OfflineCompilation);
        console.log(GraphicsInfo.ShaderSourceString, GraphicsInfo.ShaderSourceFile, GraphicsInfo.ShaderByteCode);
        console.log(GraphicsInfo.OpenGLCoreProfile, GraphicsInfo.SurfaceFormatOpenGLES, typeof GraphicsInfo.api);
        Qt.quit();
    }
}
