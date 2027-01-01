# For mesa-aurora's build: EL 10's is older. By its subprojects/wayland-protocols.wrap.
Name:           wayland-protocols
Version:        1.50
Release:        1%{?dist}
Summary:        Wayland protocols that are not in the core
License:        MIT
URL:            https://wayland.freedesktop.org
Source0:        wayland-protocols-%{version}.tar.xz
BuildArch:      noarch
BuildRequires:  gcc meson wayland-devel

%description
Protocols that add to Wayland's own.

%package devel
Summary:        Wayland protocols that are not in the core

%description devel
Protocols that add to Wayland's own.

%prep
%autosetup

%build
%meson -Dtests=false
%meson_build

%install
%meson_install

%files devel
%license COPYING
%{_datadir}/wayland-protocols
%{_datadir}/pkgconfig/wayland-protocols.pc
%{_includedir}/wayland-protocols
