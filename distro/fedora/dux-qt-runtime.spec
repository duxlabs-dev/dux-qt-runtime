%global tag 0.3.2

Name:           dux-qt-runtime
Version:        %{tag}
Release:        1%{?dist}
Summary:        Quickshell QML runtime as a shared library with a C entry point

License:        LGPL-3.0-only
URL:            https://github.com/duxlabs-dev/dux-qt-runtime
Source0:        %{url}/archive/v%{tag}/%{name}-%{tag}.tar.gz

BuildRequires:  cmake
BuildRequires:  gcc-c++
BuildRequires:  ninja-build
BuildRequires:  pkgconfig
BuildRequires:  cmake(Qt6Core) >= 6.8.0
BuildRequires:  cmake(Qt6DBus)
BuildRequires:  cmake(Qt6Network)
BuildRequires:  cmake(Qt6Qml)
BuildRequires:  cmake(Qt6Quick)
BuildRequires:  cmake(Qt6QuickControls2)
BuildRequires:  cmake(Qt6ShaderTools)
BuildRequires:  cmake(Qt6WaylandClient)
BuildRequires:  cmake(Qt6Widgets)
BuildRequires:  qt6-qtbase-private-devel
BuildRequires:  pkgconfig(CLI11)
BuildRequires:  cpptrace-devel
BuildRequires:  libdwarf-devel
BuildRequires:  pkgconfig(libzstd)
BuildRequires:  pkgconfig(egl)
BuildRequires:  pkgconfig(gbm)
BuildRequires:  pkgconfig(glib-2.0)
BuildRequires:  pkgconfig(gobject-2.0)
BuildRequires:  pkgconfig(libdrm)
BuildRequires:  pkgconfig(libpipewire-0.3)
BuildRequires:  pkgconfig(pam)
BuildRequires:  pkgconfig(polkit-agent-1)
BuildRequires:  pkgconfig(polkit-gobject-1)
BuildRequires:  pkgconfig(wayland-client)
BuildRequires:  pkgconfig(wayland-server)
BuildRequires:  pkgconfig(wayland-protocols) >= 1.41
BuildRequires:  pkgconfig(xcb)
BuildRequires:  pkgconfig(xkbcommon)
BuildRequires:  spirv-tools
BuildRequires:  vulkan-headers
BuildRequires:  wayland-devel

Requires:       qt6-qtwayland%{?_isa}
Recommends:     qt6-qtsvg%{?_isa}
Recommends:     bubblewrap

Provides:       dux-qt-base = %{version}-%{release}
Obsoletes:      dux-qt-base < %{version}-%{release}
Conflicts:      %{name}-git

%description
Quickshell QML runtime, built as libdux-qt-runtime.so. Exposes the quickshell
command line as dqr_main() so Go and C programs can embed it. QML modules are
compiled into the library.

%package        devel
Summary:        Development files for %{name}
Requires:       %{name}%{?_isa} = %{version}-%{release}
Requires:       pkgconfig
Provides:       dux-qt-base-devel = %{version}-%{release}
Obsoletes:      dux-qt-base-devel < %{version}-%{release}
Conflicts:      %{name}-git-devel

%description    devel
Header and pkg-config file for linking against libdux-qt-runtime. Go consumers
use `#cgo pkg-config: dux-qt-runtime`.

%prep
%autosetup -n %{name}-%{tag} -p1

%build
%cmake -GNinja \
        -DCMAKE_BUILD_TYPE=RelWithDebInfo \
        -DCMAKE_INSTALL_LIBDIR=%{_lib} \
        -DDISTRIBUTOR="Fedora COPR (%{name})" \
        -DGIT_REVISION="v%{tag}"
%cmake_build

%install
%cmake_install

%files
%license LICENSE LICENSE-GPL
%doc README.md UPSTREAM.md changelog/v%{tag}.md
%{_libdir}/libdux-qt-runtime.so.0
%{_libdir}/libdux-qt-runtime.so.0.*
%{_datadir}/dux-qt-runtime/

%files devel
%doc BUILD.md
%{_includedir}/dux-qt-runtime/
%{_libdir}/libdux-qt-runtime.so
%{_libdir}/pkgconfig/dux-qt-runtime.pc

%changelog
* Fri Nov 06 2026 Avenge Media <AvengeMedia.US@gmail.com> - 0.3.2-1
- initial library packaging
