# psboot in a browser

<https://platforms.psboot.dev/web/>: psboot at `../psboot.rev`, built with its cargo feature `handoff`, in
[unkernel](https://github.com/pithings/unkernel), Linux compiled to WebAssembly. psboot finds the entries and shows its
menu; the page (`host.mjs`) boots the one picked, on unkernel's kernel. Container images are pulled through
`registry-proxy/`, a Cloudflare Worker at proxy.psboot.dev that Cloudflare builds on every push to main.

```sh
git clone https://github.com/psboot-dev/psboot web/psboot
git -C web/psboot checkout "$(cut -d' ' -f1 psboot.rev)"
web/psboot.sh                              # web/psboot-aarch64 and the npm packages
node web/test.mjs web/psboot-aarch64       # and container-test.mjs: psboot in unkernel under Node 24
web/build.sh web/psboot-aarch64 web/site   # the page
```

The workflow `web` runs these; `web-bootc`, by hand, boots bootc images pulled and installed.

## License

Apache-2.0. unkernel's SDK is MIT and its kernel GPL-2.0, xterm.js and fzstd are MIT, and the sample disks are Alpine's
and Debian's packages under their own licences.
