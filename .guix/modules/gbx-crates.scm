;;; SPDX-License-Identifier: MIT
;;; The crates gbx builds with, from Cargo.lock.  After changing Cargo.lock,
;;; regenerate the inputs:
;;;
;;;   guix import --insert=.guix/modules/gbx-crates.scm crate \
;;;     --lockfile=Cargo.lock gbx
;;;
;;; and remove the definitions that are no longer used.  Crates that ship
;;; prebuilt Windows libraries have them deleted, as in Guix.
(define-module (gbx-crates)
  #:use-module (guix build-system cargo)
  #:export (lookup-cargo-inputs))

(define rust-adler2-2.0.1
  (crate-source "adler2" "2.0.1"
                "1ymy18s9hs7ya1pjc9864l30wk8p2qfqdi7mhhcc5nfakxbij09j"))

(define rust-aho-corasick-1.1.5
  (crate-source "aho-corasick" "1.1.5"
                "1fhjkp2nbs7gg4y1b68hpc8028rpax8aiscfh9b60q78m4pn90n9"))

(define rust-anyhow-1.0.105
  (crate-source "anyhow" "1.0.105"
                "00nrrzik3z7jyc4x4ga1mkhp31j19lfx9yjwkbb86mmqi70k3f9c"))

(define rust-asn1-rs-0.7.2
  (crate-source "asn1-rs" "0.7.2"
                "1n6raa3ak53nhjk98m76vqf0lzwr6nw22p48ivgsbp2gmi83mx5p"))

(define rust-asn1-rs-derive-0.6.0
  (crate-source "asn1-rs-derive" "0.6.0"
                "0b7fpyjs2kyb2i922br5mbg8rml46rihr8qmcpdyj2a93sdy829i"))

(define rust-asn1-rs-impl-0.2.0
  (crate-source "asn1-rs-impl" "0.2.0"
                "1xv56m0wrwix4av3w86sih1nsa5g1dgfz135lz1qdznn5h60a63v"))

(define rust-async-channel-2.5.0
  (crate-source "async-channel" "2.5.0"
                "1ljq24ig8lgs2555myrrjighycpx2mbjgrm3q7lpa6rdsmnxjklj"))

(define rust-atk-0.19.0
  (crate-source "atk" "0.19.0"
                "1my19jr14mq0k48nhillfycr5zh3plkqa9f9pmhq8fipsgsn42kq"))

(define rust-atk-sys-0.19.0
  (crate-source "atk-sys" "0.19.0"
                "19c4f5flfcawg8795vn3386jd8il43jbhlw6ac3f7nnys49hzzan"))

(define rust-atomic-waker-1.1.2
  (crate-source "atomic-waker" "1.1.2"
                "1h5av1lw56m0jf0fd3bchxq8a30xv0b4wv8s4zkp4s0i7mfvs18m"))

(define rust-autocfg-1.5.2
  (crate-source "autocfg" "1.5.2"
                "030dfb4w31ca1b63il65p90ay6flh9dklp2dql7zy47jwxx7cz8h"))

(define rust-base64-0.21.7
  (crate-source "base64" "0.21.7"
                "0rw52yvsk75kar9wgqfwgb414kvil1gn7mqkrhn9zf1537mpsacx"))

(define rust-base64-0.22.1
  (crate-source "base64" "0.22.1"
                "1imqzgh7bxcikp5vx3shqvw9j09g9ly0xr0jma0q66i52r7jbcvj"))

(define rust-base64-0.23.1
  (crate-source "base64" "0.23.1"
                "19cdw4vh3d8qndbxjmbf6ddvmpicyddg704b4fjxjlchz7ncs1xc"))

(define rust-bit-set-0.11.1
  (crate-source "bit-set" "0.11.1"
                "0739d91jr6k2rbmbcsh26sx6srd40rcl7wkv9yj597r2wia77n2n"))

(define rust-bit-vec-0.10.2
  (crate-source "bit-vec" "0.10.2"
                "1842f2ls7gd8lg12y9af6lswp3w716rxcp549kbi3r1bwzqkll3j"))

(define rust-bit-vec-0.9.1
  (crate-source "bit-vec" "0.9.1"
                "0l9zc1dkjmqykbfx1j14rnfy9rl1pjj5hwjs8j311zn1lby9h5xp"))

(define rust-bitflags-2.13.2
  (crate-source "bitflags" "2.13.2"
                "01hbgjwvid66850fzi76mvn5f2bqycx6sf165ng1kfjqq9bl1v9x"))

(define rust-block-buffer-0.10.4
  (crate-source "block-buffer" "0.10.4"
                "0w9sa2ypmrsqqvc20nhwr75wbb5cjr4kkyhpjm1z1lv2kdicfy1h"))

(define rust-block-buffer-0.12.2
  (crate-source "block-buffer" "0.12.2"
                "1myzf1ngq2j8awk0l42f02xf5pfwni1r6nkrzq3aci0br5q35xxh"))

(define rust-block2-0.6.2
  (crate-source "block2" "0.6.2"
                "1xcfllzx6c3jc554nmb5qy6xmlkl6l6j5ib4wd11800n0n3rvsyd"))

(define rust-bumpalo-3.20.4
  (crate-source "bumpalo" "3.20.4"
                "1nrq69ym33pmydashsxw1447a0r3v1q87drch9xzpchyzmkcz847"))

(define rust-byteorder-1.5.1
  (crate-source "byteorder" "1.5.1"
                "05n8g7cr2y6x9cv0q4vidixq841wwzgrgj4dmz3lgxdrqfm0gyrl"))

(define rust-bytes-1.12.2
  (crate-source "bytes" "1.12.2"
                "0z6xjs7a66qmhag9nlvv8m4wnk370c8cg8l4qqr8fbay06yzwvbp"))

(define rust-cairo-rs-0.22.11
  (crate-source "cairo-rs" "0.22.11"
                "058qdrzrmvpnb1ra2a0l5y1nk7xnl8fyqf44jf4fczz1d817zgv2"))

(define rust-cairo-sys-rs-0.22.9
  (crate-source "cairo-sys-rs" "0.22.9"
                "08gfgd0rcx834shdcbcrcqxpnxcwgdj6jmkjqscgdn1s20qq2m7f"))

(define rust-camino-1.2.6
  (crate-source "camino" "1.2.6"
                "14g55g2pn08yb29rqq8nqdbp4cial62x1bn87jga652c9c7d7fmv"))

(define rust-cargo-metadata-0.23.1
  (crate-source "cargo_metadata" "0.23.1"
                "1sddycfscjy47av3ykzykqgz8zjds0i00gcxs76vw4x1n0bpv67g"))

(define rust-cargo-platform-0.3.3
  (crate-source "cargo-platform" "0.3.3"
                "1fm418dzcc5rm8qm8a5vlrql7vamflwic3m05vhzl5crfgd6206x"))

(define rust-cargo-toml-1.0.1
  (crate-source "cargo_toml" "1.0.1"
                "1fgh2hilcdqghaj31smjj5iwwv84vbr1g534099ilw8yfmpb5x42"))

(define rust-cc-1.14.0
  (crate-source "cc" "1.14.0"
                "1jczkyxhhxcziakj06cjjzira10k9lpncdsfcj3mbjwvgw23pj72"))

(define rust-cesu8-1.1.0
  (crate-source "cesu8" "1.1.0"
                "0g6q58wa7khxrxcxgnqyi9s1z2cjywwwd3hzr5c55wskhx6s0hvd"))

(define rust-cfb-0.14.0
  (crate-source "cfb" "0.14.0"
                "1qzckkss8bym4rqq4iwwp2nc5jay53nqnspx4l41phz9vamxqix3"))

(define rust-cfg-expr-0.20.11
  (crate-source "cfg-expr" "0.20.11"
                "1zv3arr0gny5zwy2cpqxzq7dl8p5sy6sz78dn47j3fazfn14vm7d"))

(define rust-cfg-if-1.0.5
  (crate-source "cfg-if" "1.0.5"
                "0026j56901nzjraap3da0a8njw42j66zcxnn6s2s9aa5bcblhxjf"))

(define rust-combine-4.6.10
  (crate-source "combine" "4.6.10"
                "08nwz1brql5mshb4mmf9jkjdz3wclf0wx58m7nw2bid0lrdw4xa9"))

(define rust-concurrent-queue-2.5.0
  (crate-source "concurrent-queue" "2.5.0"
                "0wrr3mzq2ijdkxwndhf79k952cp4zkz35ray8hvsxl96xrx1k82c"))

(define rust-const-oid-0.10.3
  (crate-source "const-oid" "0.10.3"
                "16is3l224m0m7lc2zqhmnfhv8mljkv1274v8k6hj32imhjld95dy"))

(define rust-cookie-0.18.4
  (crate-source "cookie" "0.18.4"
                "044hi1bxglxi1d5wrygmppk06fc2awbmn862c92h7gah9mb5243d"))

(define rust-core-foundation-0.10.1
  (crate-source "core-foundation" "0.10.1"
                "1xjns6dqf36rni2x9f47b65grxwdm20kwdg9lhmzdrrkwadcv9mj"))

(define rust-core-foundation-sys-0.8.7
  (crate-source "core-foundation-sys" "0.8.7"
                "12w8j73lazxmr1z0h98hf3z623kl8ms7g07jch7n4p8f9nwlhdkp"))

(define rust-core-graphics-0.25.0
  (crate-source "core-graphics" "0.25.0"
                "15rv1iyx5g9sy36pjf1ib6km93n8dksn2p9crx14h6f30brssjq6"))

(define rust-core-graphics-types-0.2.0
  (crate-source "core-graphics-types" "0.2.0"
                "1sqka1rz84lr3p69i1s6lggnpnznmrw4ngc5q76w9xhky80s2i1x"))

(define rust-cpufeatures-0.2.17
  (crate-source "cpufeatures" "0.2.17"
                "10023dnnaghhdl70xcds12fsx2b966sxbxjq5sxs49mvxqw5ivar"))

(define rust-cpufeatures-0.3.2
  (crate-source "cpufeatures" "0.3.2"
                "0kxsm8x6qca563r04815yb4j49afvj7zh6k7ypzixagw7gspaa3r"))

(define rust-crc32fast-1.5.6
  (crate-source "crc32fast" "1.5.6"
                "0ib9brzcw1m9i48941zxx1figfq662qzzd1qcfrb0wgangyfi6px"))

(define rust-crossbeam-channel-0.5.17
  (crate-source "crossbeam-channel" "0.5.17"
                "1wcy7y77hw7z5m140114iqxb90gsq062djd9zpkndisvgcrcrc4q"))

(define rust-crossbeam-utils-0.8.23
  (crate-source "crossbeam-utils" "0.8.23"
                "1ilan2nw7fvka8hki80fr57a5dgd4mvcsvwq60437j6yvlwyw7m3"))

(define rust-crypto-common-0.1.7
  (crate-source "crypto-common" "0.1.7"
                "02nn2rhfy7kvdkdjl457q2z0mklcvj9h662xrq6dzhfialh2kj3q"))

(define rust-crypto-common-0.2.2
  (crate-source "crypto-common" "0.2.2"
                "0lql5wjlrjkd3r0w32rwbgqfmgg84ms3h65ldnlckmkc3nb4qvnf"))

(define rust-cssparser-0.38.0
  (crate-source "cssparser" "0.38.0"
                "0naz1kplxs07k3n66yvaqxgrxj9hbizhv4ydvhdqq3himm1rf48i"))

(define rust-cssparser-macros-0.7.1
  (crate-source "cssparser-macros" "0.7.1"
                "06lfmf31hi4bbpfx6nmb037b6rrzjmdvwr3a5jrd04mp7ilxwifh"))

(define rust-ctor-1.0.15
  (crate-source "ctor" "1.0.15"
                "14k353yz8b1pmx6h4j7qz1v7wy4cza8imxgffnqj14yxxz9dskv3"))

(define rust-darling-0.24.1
  (crate-source "darling" "0.24.1"
                "1v625grpyqddgaslgc0kzha41vzqy91yyg80ra9vjc363f8ga5zd"))

(define rust-darling-core-0.24.1
  (crate-source "darling_core" "0.24.1"
                "1zyxlb9ypzb3pzm0l8jy09x2kvd7x7qd50b1z0caxal5fk7y4dv8"))

(define rust-darling-macro-0.24.1
  (crate-source "darling_macro" "0.24.1"
                "1197l1qqsxssys3nnz58x36nv5kzpbjipsxv6dw2yazh7rf17ira"))

(define rust-data-encoding-2.11.1
  (crate-source "data-encoding" "2.11.1"
                "01hzn6jwv19320gvk85vvvay5ljhx12srvicz292fvpl3mas90s5"))

(define rust-der-parser-10.0.0
  (crate-source "der-parser" "10.0.0"
                "19n13gjidjcbj23ps6fww322zx8mz4kfs4cvsd6kqnjx84b51nh7"))

(define rust-deranged-0.5.9
  (crate-source "deranged" "0.5.9"
                "13nj445c8frp617vx84g1m5yp1gg63sg09gscbf907xdw8nfg7cy"))

(define rust-derive-more-2.1.1
  (crate-source "derive_more" "2.1.1"
                "0d5i10l4aff744jw7v4n8g6cv15rjk5mp0f1z522pc2nj7jfjlfp"))

(define rust-derive-more-impl-2.1.1
  (crate-source "derive_more-impl" "2.1.1"
                "1jwdp836vymp35d7mfvvalplkdgk2683nv3zjlx65n1194k9g6kr"))

(define rust-digest-0.10.7
  (crate-source "digest" "0.10.7"
                "14p2n6ih29x81akj097lvz7wi9b6b9hvls0lwrv7b6xwyy0s5ncy"))

(define rust-digest-0.11.3
  (crate-source "digest" "0.11.3"
                "1hnmhd4rkybr11292w42pz9ppzx1h49glrhqg107k4s1b2xnvpgi"
                #:snippet '(delete-file-recursively "tests")))

(define rust-dirs-7.0.0
  (crate-source "dirs" "7.0.0"
                "13yd3nyg81jrqqk8vlnvdsi5dx31xqghk8sclawqjbn8ncix8mwd"))

(define rust-dirs-sys-0.5.0
  (crate-source "dirs-sys" "0.5.0"
                "1aqzpgq6ampza6v012gm2dppx9k35cdycbj54808ksbys9k366p0"))

(define rust-dispatch2-0.3.1
  (crate-source "dispatch2" "0.3.1"
                "0f5xmnbzpaz1g80m27kd804p75nswh0ikb6wvqh4ba3x9rz3c3hy"))

(define rust-displaydoc-0.2.7
  (crate-source "displaydoc" "0.2.7"
                "1a42mwpgpwcqq2qqgkcc630wvsc2p2dkmgacjnclginwfz9js8y6"))

(define rust-dlopen2-0.8.2
  (crate-source "dlopen2" "0.8.2"
                "1m647mg11ly4f78z34hcndkk4byn25z876y42pid2rlf2pa5nb2y"))

(define rust-dlopen2-derive-0.4.3
  (crate-source "dlopen2_derive" "0.4.3"
                "13vwwh48rlhb679cy15sxs0ppv3k4rkliv07hwx9k03mhy0vgfqg"))

(define rust-dom-query-0.30.0
  (crate-source "dom_query" "0.30.0"
                "0xfjjsff6lpy8lhqz9n5rknx94ralv9w4rssakjqi2qs59vlynxk"))

(define rust-dpi-0.1.2
  (crate-source "dpi" "0.1.2"
                "0xhsvzgjvdch2fwmfc9vkb708b0q59b6imypyjlgbiigyb74rcfq"))

(define rust-dtoa-1.0.11
  (crate-source "dtoa" "1.0.11"
                "1405jvczpxf1zd3nsvw02r50hr2k6argq6jkgdf04prd9s1g8g2c"))

(define rust-dtoa-short-0.3.5
  (crate-source "dtoa-short" "0.3.5"
                "11rwnkgql5jilsmwxpx6hjzkgyrbdmx1d71s0jyrjqm5nski25fd"))

(define rust-dunce-1.0.5
  (crate-source "dunce" "1.0.5"
                "04y8wwv3vvcqaqmqzssi6k0ii9gs6fpz96j5w9nky2ccsl23axwj"))

(define rust-dyn-clone-1.0.20
  (crate-source "dyn-clone" "1.0.20"
                "0m956cxcg8v2n8kmz6xs5zl13k2fak3zkapzfzzp7pxih6hix26h"))

(define rust-embed-plist-1.2.2
  (crate-source "embed_plist" "1.2.2"
                "1drvfi1lh9lh8b7pcqp98jdigzsji0kfavbrv126c69pbfgbixjf"))

(define rust-embed-resource-3.0.12
  (crate-source "embed-resource" "3.0.12"
                "17r4794rvg84pwqq02yalqvf85l0hjqh04pydqz6gckybrxlhs31"))

(define rust-equivalent-1.0.3
  (crate-source "equivalent" "1.0.3"
                "09nqddaa84mix3vil6r02jlmya3qypi4j45dhzb8yphf83ap9l80"))

(define rust-erased-serde-0.4.12
  (crate-source "erased-serde" "0.4.12"
                "0xchh2c3npnyaax77bsi8ddphpix1x6s3k5qsr05m76y96bbnm4c"))

(define rust-errno-0.3.15
  (crate-source "errno" "0.3.15"
                "0xj7g0gdrgylxchyzxpfvvb5322j87zbhgal3pjr1fyfyiw6wpg3"))

(define rust-event-listener-5.4.2
  (crate-source "event-listener" "5.4.2"
                "1lk9sv7r07l58jk263s18896l55mx9jv0g1rm4hj2mpi3paas8ss"))

(define rust-event-listener-strategy-0.5.4
  (crate-source "event-listener-strategy" "0.5.4"
                "14rv18av8s7n8yixg38bxp5vg2qs394rl1w052by5npzmbgz7scb"))

(define rust-fastrand-2.5.0
  (crate-source "fastrand" "2.5.0"
                "08q2r30y62winysimnlpbvw9kiwn0rmdlidqlmzd6z90mv764z6s"))

(define rust-fdeflate-0.3.7
  (crate-source "fdeflate" "0.3.7"
                "130ga18vyxbb5idbgi07njymdaavvk6j08yh1dfarm294ssm6s0y"
                #:snippet '(delete-file-recursively "tests")))

(define rust-field-offset-0.3.7
  (crate-source "field-offset" "0.3.7"
                "0sp2qw41vkgb9x0q1qzliinbqpm3fpv5lwzi7l8gz04nb3zmq2iv"))

(define rust-find-msvc-tools-0.1.18
  (crate-source "find-msvc-tools" "0.1.18"
                "1hb0246jmyc8dd4baa85cg7mm9l7fq6xlv320jhsfjcbpjjqbpsb"))

(define rust-flate2-1.1.11
  (crate-source "flate2" "1.1.11"
                "1i44w2j9sw5lqvkrw0d0d3dnn84zrz3nzlsyyrq6wr3b68l4jvb2"
                #:snippet '(for-each delete-file-recursively
                                     '("examples" "tests"))))

(define rust-fnv-1.0.7
  (crate-source "fnv" "1.0.7"
                "1hc2mcqha06aibcaza94vbi81j6pr9a1bbxrxjfhc91zin8yr7iz"))

(define rust-foldhash-0.2.0
  (crate-source "foldhash" "0.2.0"
                "1nvgylb099s11xpfm1kn2wcsql080nqmnhj1l25bp3r2b35j9kkp"))

(define rust-foreign-types-0.5.0
  (crate-source "foreign-types" "0.5.0"
                "0rfr2zfxnx9rz3292z5nyk8qs2iirznn5ff3rd4vgdwza6mdjdyp"))

(define rust-foreign-types-macros-0.2.4
  (crate-source "foreign-types-macros" "0.2.4"
                "09aj8wl64pqvm6ix1800khgypdhinwinxhfv7n3yn5b95qc90lga"))

(define rust-foreign-types-shared-0.3.1
  (crate-source "foreign-types-shared" "0.3.1"
                "0nykdvv41a3d4py61bylmlwjhhvdm0b3bcj9vxhqgxaxnp5ik6ma"))

(define rust-form-urlencoded-1.2.3
  (crate-source "form_urlencoded" "1.2.3"
                "0vph40jb1qvkvl52aigslr0hvbg1dhiwdwaxg48i5yxgkqcqk95g"))

(define rust-futures-channel-0.3.34
  (crate-source "futures-channel" "0.3.34"
                "1i4kwcanpaphn1ax62ci3nx176kglxqx0gnhzqpqdr1rkpbf7ydi"))

(define rust-futures-core-0.3.34
  (crate-source "futures-core" "0.3.34"
                "0pjgv4fx0np6hrs5sz5a2phabwv0z70yr51v03injbi44bjrkmlj"))

(define rust-futures-executor-0.3.34
  (crate-source "futures-executor" "0.3.34"
                "0cjl3y7jgg60wwb96ikxj23r6q91ylvx8v675yychv1w3b7lf6q3"))

(define rust-futures-io-0.3.34
  (crate-source "futures-io" "0.3.34"
                "1v9z6wj92ra18kpv0xig21hgpzrvcwmcr8fszyzh64yyay0zmh2k"))

(define rust-futures-macro-0.3.34
  (crate-source "futures-macro" "0.3.34"
                "0i0czvcvsqq4hrccibq2f23004si5z34zjwdxfmqhlrmm15nbfcz"))

(define rust-futures-sink-0.3.34
  (crate-source "futures-sink" "0.3.34"
                "07cfvrgc3vxk6sw5g8a8dnrm1mzg6d5mwy08ywa1sgyhyxml4i0r"))

(define rust-futures-task-0.3.34
  (crate-source "futures-task" "0.3.34"
                "1zfilqs8nwlfqz4prk7ihvpp5avvzins87ibzlxzq5fhs7ipshfd"))

(define rust-futures-util-0.3.34
  (crate-source "futures-util" "0.3.34"
                "1g3r9ghzq7c2fh34lis43i72xavk9p84npgfwgb5vfpqcwjajl0d"))

(define rust-gdk-0.19.0
  (crate-source "gdk" "0.19.0"
                "19pwir0lcxyski6l7461a88b8gm20364i3hifxngxsdhm1zrmdsh"))

(define rust-gdk-pixbuf-0.22.11
  (crate-source "gdk-pixbuf" "0.22.11"
                "0ybh9rk1nx9m4z5d3kz8iiyh11lki246wzvlyrxrzsqk36bl9fxa"))

(define rust-gdk-pixbuf-sys-0.22.9
  (crate-source "gdk-pixbuf-sys" "0.22.9"
                "1zsvliblj2nfyvib6a93kw434hxsvvx8pxqbcndmyxx39clhjllx"))

(define rust-gdk-sys-0.19.0
  (crate-source "gdk-sys" "0.19.0"
                "0l4fx31lynmlb8xa2kwd5f6l957ysw5q2d1wxg58v484ybic4fj6"))

(define rust-gdkwayland-sys-0.19.0
  (crate-source "gdkwayland-sys" "0.19.0"
                "0bll8qmgzissl0z1s7w51kh5knz5703dkv0k6nd52lh91k79wmc2"))

(define rust-generic-array-0.14.7
  (crate-source "generic-array" "0.14.7"
                "16lyyrzrljfq424c3n8kfwkqihlimmsg5nhshbbp48np3yjrqr45"))

(define rust-getrandom-0.2.17
  (crate-source "getrandom" "0.2.17"
                "1l2ac6jfj9xhpjjgmcx6s1x89bbnw9x6j9258yy6xjkzpq0bqapz"))

(define rust-getrandom-0.3.4
  (crate-source "getrandom" "0.3.4"
                "1zbpvpicry9lrbjmkd4msgj3ihff1q92i334chk7pzf46xffz7c9"))

(define rust-getrandom-0.4.4
  (crate-source "getrandom" "0.4.4"
                "0gwg306rk0gnssq865nm4svq662rphzk0b8jasbpg2h4vmn3fxaz"))

(define rust-gio-0.22.11
  (crate-source "gio" "0.22.11"
                "1cqk80pfpimyybnrdc4h888jlw39mv69ilkqibv8nfxb5dl90sak"))

(define rust-gio-sys-0.22.11
  (crate-source "gio-sys" "0.22.11"
                "0sg6d7kg924ihh0spgxphv8yj1y4d35nrgq9y53m0iws1x4m7hmr"))

(define rust-glib-0.22.11
  (crate-source "glib" "0.22.11"
                "1nh4yridkf1pn3w17iszfilzq3m9hajj76yfwld781rajzqwpi69"))

(define rust-glib-macros-0.22.11
  (crate-source "glib-macros" "0.22.11"
                "14shqf60k8nz4md4b6z00aa8947li57bcy7j7k4hi484w9a4w0fl"))

(define rust-glib-sys-0.22.11
  (crate-source "glib-sys" "0.22.11"
                "0pblkq0kd4xa748mvqn1jmhvf0g0y63vhrgpk25nkhi98nwyh0cb"))

(define rust-glob-0.3.4
  (crate-source "glob" "0.3.4"
                "02zby4rsidb2ksrnysyrsaap7rk6wpp7vl5chflndafhl5gaisz4"))

(define rust-gobject-sys-0.22.9
  (crate-source "gobject-sys" "0.22.9"
                "0d1q0p19512mvm9f13shg7b3v3q712gz73barccrigcnlsdmqn87"))

(define rust-gtk-0.19.0
  (crate-source "gtk" "0.19.0"
                "1l6fpz32s9dslx9d28qy3hpgidfj8hh302ssalfll1bpq6psyv58"))

(define rust-gtk-sys-0.19.0
  (crate-source "gtk-sys" "0.19.0"
                "125l72vkzqzy157zx2j4rk3z31cr1idmjwr3nfc6bkm2qiaz1rm0"))

(define rust-gtk3-macros-0.19.0
  (crate-source "gtk3-macros" "0.19.0"
                "1kwm7nyr7rz661j7ad6jhlgkdnxcbbp4x3dbig24yk0crcgy5k2z"))

(define rust-hashbrown-0.17.2
  (crate-source "hashbrown" "0.17.2"
                "1g1194xfmdlc8wl098vwg4cqxfh51jwsxyk28glb5zx5lqhslpkk"))

(define rust-heck-0.5.0
  (crate-source "heck" "0.5.0"
                "1sjmpsdl8czyh9ywl3qcsfsq9a307dg4ni2vnlwgnzzqhc4y0113"))

(define rust-html5ever-0.40.1
  (crate-source "html5ever" "0.40.1"
                "0c5ir7kflajcwc4821wr85xpmg0l06n2gayx49fmb3k0gqvilsj5"))

(define rust-http-1.6.0
  (crate-source "http" "1.6.0"
                "01bwhmdilbfw6wznrrsikz44yfig4nncicx5za11fbc0hb8c4zd0"))

(define rust-http-body-1.1.0
  (crate-source "http-body" "1.1.0"
                "0b5wj0rdj8p03k20q8x0jy249amg2db919fnmh7zcrgf2clqyana"))

(define rust-http-body-util-0.1.5
  (crate-source "http-body-util" "0.1.5"
                "07773iilap808wjp6vywlq15zkgwnswqzrv270zxvg2z9biry5i3"))

(define rust-httparse-1.10.1
  (crate-source "httparse" "1.10.1"
                "11ycd554bw2dkgw0q61xsa7a4jn1wb1xbfacmf3dbwsikvkkvgvd"))

(define rust-httpdate-1.0.4
  (crate-source "httpdate" "1.0.4"
                "1cr5q2af1ih51m38vca2bpvm0snzndaj7gg2vddkis1c9dn5rmv2"))

(define rust-hybrid-array-0.4.16
  (crate-source "hybrid-array" "0.4.16"
                "129a0wbr6pj1197zdc7m1j8ndwdk4nisaxn9np4c58mq515vbnmx"))

(define rust-hyper-1.13.1
  (crate-source "hyper" "1.13.1"
                "037b4qjv4j3lqbg7prihc3rilsld4pi9939cf5pq2n9383i06h8b"))

(define rust-hyper-util-0.1.22
  (crate-source "hyper-util" "0.1.22"
                "12i6iqv84axyf8hc57wq5gqz72c42jdbw7n3m9lgn04697q69bwl"))

(define rust-ico-0.6.0
  (crate-source "ico" "0.6.0"
                "0rz19n1qs58hhhlrnf169ahzw0284p2qvgcqs3fdir41c3b98pnp"))

(define rust-icu-collections-2.4.0
  (crate-source "icu_collections" "2.4.0"
                "1p85w6wf2bfyv1ffbgzln8n440nczv8kw9k3iknhy56kl110l2gy"))

(define rust-icu-locale-core-2.4.0
  (crate-source "icu_locale_core" "2.4.0"
                "1h44m6jbiff814wpllybb93010nhlb7l28acvk82hrbwq5brpli5"))

(define rust-icu-normalizer-2.4.0
  (crate-source "icu_normalizer" "2.4.0"
                "16f5hzppvfl136p72ikfdpblljnqjilan8vzzs3mq83g9263njj0"))

(define rust-icu-normalizer-data-2.4.0
  (crate-source "icu_normalizer_data" "2.4.0"
                "1g4cir7jji6wlv98rkmrqv5a3jz9n46f5jd0gyizfhblzf5hiw10"))

(define rust-icu-properties-2.4.0
  (crate-source "icu_properties" "2.4.0"
                "17rpgbrwk5963yaqizl2xq3przhxdi1qdgwqz1y8y5an3jckva1f"))

(define rust-icu-properties-data-2.4.0
  (crate-source "icu_properties_data" "2.4.0"
                "1kyzmmgm1jqlfcpqr3nc0wqvnhz7a21khq81wlzicayhhapjk3xr"))

(define rust-icu-provider-2.4.0
  (crate-source "icu_provider" "2.4.0"
                "05458rwq7bnw05z1b7dfiyda0wdr56rr0481izp8ii9naqqrjc21"))

(define rust-ident-case-1.0.1
  (crate-source "ident_case" "1.0.1"
                "0fac21q6pwns8gh1hz3nbq15j8fi441ncl6w4vlnd1cmc55kiq5r"))

(define rust-idna-1.1.0
  (crate-source "idna" "1.1.0"
                "1pp4n7hppm480zcx411dsv9wfibai00wbpgnjj4qj0xa7kr7a21v"))

(define rust-idna-adapter-1.2.2
  (crate-source "idna_adapter" "1.2.2"
                "0557p76l8hj35r9zn1yv7c6x1c0qbrsffmg80n0yy8361ly3fs6b"))

(define rust-indexmap-2.15.0
  (crate-source "indexmap" "2.15.0"
                "0y2bl7pvzwl5wqr79py3l3w7rmj2lsdy8x8sr4h2pcxdqprxkxvr"))

(define rust-infer-0.22.0
  (crate-source "infer" "0.22.0"
                "1x01891grqni412z2733767752rlbgkw5jcpfzgphldx7i1hs87l"))

(define rust-ipnet-2.12.3
  (crate-source "ipnet" "2.12.3"
                "0cy49pzixmxw6n885in5v86p1q480p6wdk022dwr8w09j5mnwz80"))

(define rust-itoa-1.0.19
  (crate-source "itoa" "1.0.19"
                "1m44ca6ihrapjhlfy1vn4zj207qyhizbv0c1iwgnr6ksc575gl9v"))

(define rust-javascriptcore-rs-2.1.0
  (crate-source "javascriptcore-rs" "2.1.0"
                "1aibfq47rmsa8jihsllxhlahgc2v748ijj1nmhjwsw551fpdd0bl"))

(define rust-javascriptcore-rs-sys-2.1.0
  (crate-source "javascriptcore-rs-sys" "2.1.0"
                "1zqirp8wrwrc993r5219r5i3fbxncivl9q94aalb6kfxk0ssvl56"))

(define rust-jni-0.21.1
  (crate-source "jni" "0.21.1"
                "15wczfkr2r45slsljby12ymf2hij8wi5b104ghck9byjnwmsm1qs"))

(define rust-jni-sys-0.3.1
  (crate-source "jni-sys" "0.3.1"
                "0n1j8fbz081w1igfrpc79n6vgm7h3ik34nziy5fjgq5nz7hm59j1"))

(define rust-jni-sys-0.4.1
  (crate-source "jni-sys" "0.4.1"
                "1wlahx6f2zhczdjqyn8mk7kshb8x5vsd927sn3lvw41rrf47ldy6"))

(define rust-jni-sys-macros-0.4.1
  (crate-source "jni-sys-macros" "0.4.1"
                "0r32gbabrak15a7p487765b5wc0jcna2yv88mk6m1zjqyi1bkh1q"))

(define rust-js-sys-0.3.107
  (crate-source "js-sys" "0.3.107"
                "0fjdb084avbdxqb6n14lzszwn91wg88npasfym7bz2q9ahhrvh4d"))

(define rust-json-patch-5.0.0
  (crate-source "json-patch" "5.0.0"
                "05snn2b1q38l8sb147hpqv30rfnwjrgi83hf0qnx7fmrf67mqada"))

(define rust-jsonptr-0.8.2
  (crate-source "jsonptr" "0.8.2"
                "0ldzcknjshxkap3ygrnpcnqp85hqq94npazgfxysqyic6scjvhkj"))

(define rust-keyboard-types-0.8.3
  (crate-source "keyboard-types" "0.8.3"
                "13dj6jsk4rr4kqghlxyr3ql7ajfrg65awc1h4c21mris80xqbghg"))

(define rust-lazy-static-1.5.1
  (crate-source "lazy_static" "1.5.1"
                "1yqaqmp510xw2ldpw88mx9b5s5qj8flb4rw0wd9ks1zpk9j0z1r0"))

(define rust-libc-0.2.191
  (crate-source "libc" "0.2.191"
                "02i4j7pjh129y92rijaia4576131fa2xjsii1dc3c1fnlv4qgkb5"))

(define rust-libredox-0.1.25
  (crate-source "libredox" "0.1.25"
                "078pc91l1c1w9hbzi7m4ph5qjnk4i2zgsqhg4hx80yh7yv591zv1"))

(define rust-link-section-0.19.5
  (crate-source "link-section" "0.19.5"
                "01sk2miam9ga9vpqqhjhrl74ziv4gvg0lbv8yjz9xaqni29cglwi"))

(define rust-litemap-0.8.3
  (crate-source "litemap" "0.8.3"
                "1bpgpj87560hmckh3875fbahpmfxbk4g8pzns84h3ykf3nfx3na7"))

(define rust-lock-api-0.4.14
  (crate-source "lock_api" "0.4.14"
                "0rg9mhx7vdpajfxvdjmgmlyrn20ligzqvn8ifmaz7dc79gkrjhr2"))

(define rust-log-0.4.35
  (crate-source "log" "0.4.35"
                "0p002750b2hab9bnlxxrvk5g9dvyaf23kiy39s6wsi6s29nzh5ax"))

(define rust-markup5ever-0.40.0
  (crate-source "markup5ever" "0.40.0"
                "0hm8wcwpxqw48jymvmrhc0lnwwgfq5w6f4v0wlcmf3samildrcqa"))

(define rust-memchr-2.8.4
  (crate-source "memchr" "2.8.4"
                "0dpbhrfz8165pbmsc9rfiqdi5ck5i26hzh2y1d9b2z513ydxfrj5"))

(define rust-memoffset-0.9.1
  (crate-source "memoffset" "0.9.1"
                "12i17wh9a9plx869g7j4whf62xw68k5zd4k0k5nh6ys5mszid028"))

(define rust-mime-0.3.18
  (crate-source "mime" "0.3.18"
                "18dzfqp5gaza7lg8qqpq1xh83zw79b1al3zryaacy5w1krd8z16m"))

(define rust-minimal-lexical-0.2.1
  (crate-source "minimal-lexical" "0.2.1"
                "16ppc5g84aijpri4jzv14rvcnslvlpphbszc7zzp6vfkddf4qdb8"))

(define rust-miniz-oxide-0.8.9
  (crate-source "miniz_oxide" "0.8.9"
                "05k3pdg8bjjzayq3rf0qhpirq9k37pxnasfn4arbs17phqn6m9qz"))

(define rust-miniz-oxide-0.9.1
  (crate-source "miniz_oxide" "0.9.1"
                "0k2bgjzk2sbsynpsv4wizwxbqp6vs7g08y5anbkrh3l6a15bqgxn"))

(define rust-mio-1.2.6
  (crate-source "mio" "1.2.6"
                "02ywxgxcxzyr1y8xh5j9xygsz77hrgij8bb7q2s1cs2700p2ip1c"))

(define rust-muda-0.22.3
  (crate-source "muda" "0.22.3"
                "0hv3zzbnyybqgvfz2zr4l44lfibj9378qkb1845fkhwyp143q1x5"))

(define rust-ndk-0.9.0
  (crate-source "ndk" "0.9.0"
                "1m32zpmi5w1pf3j47k6k5fw395dc7aj8d0mdpsv53lqkprxjxx63"))

(define rust-ndk-context-0.1.1
  (crate-source "ndk-context" "0.1.1"
                "12sai3dqsblsvfd1l1zab0z6xsnlha3xsfl7kagdnmj3an3jvc17"))

(define rust-ndk-sys-0.6.0+11769913
  (crate-source "ndk-sys" "0.6.0+11769913"
                "0wx8r6pji20if4xs04g73gxl98nmjrfc73z0v6w1ypv6a4qdlv7f"))

(define rust-new-debug-unreachable-1.0.6
  (crate-source "new_debug_unreachable" "1.0.6"
                "11phpf1mjxq6khk91yzcbd3ympm78m3ivl7xg6lg2c0lf66fy3k5"))

(define rust-nom-7.1.3
  (crate-source "nom" "7.1.3"
                "0jha9901wxam390jcf5pfa0qqfrgh8li787jx2ip0yk5b8y9hwyj"))

(define rust-num-bigint-0.4.8
  (crate-source "num-bigint" "0.4.8"
                "0ry3xjal8f5xhdinani268ci13h14mf7j4w0y1gflfzhw3knk7n8"))

(define rust-num-conv-0.2.2
  (crate-source "num-conv" "0.2.2"
                "0hg4f9bwmy7cwpxdkm165dmkfc8jhkkayci234jsmi5ssb33j5sj"))

(define rust-num-enum-0.7.6
  (crate-source "num_enum" "0.7.6"
                "09kg0c2y08npdv0c9dbm4m9a9wz8w2qaiqqxl4gj3v22hj1wl2sx"))

(define rust-num-enum-derive-0.7.6
  (crate-source "num_enum_derive" "0.7.6"
                "1y0x9z49s27vdas6mglqbv02sgkdmbr8ns2kwspzrp2ra81rh2b8"))

(define rust-num-integer-0.1.47
  (crate-source "num-integer" "0.1.47"
                "02z1p3azy6p10n99skrab4a6hhfd4amf2i9gm8sxqd1p9dfxkqkw"))

(define rust-num-traits-0.2.19
  (crate-source "num-traits" "0.2.19"
                "0h984rhdkkqd4ny9cif7y2azl3xdfb7768hb9irhpsch4q3gq787"))

(define rust-objc2-0.6.5
  (crate-source "objc2" "0.6.5"
                "1y41g7xhc3idzymsgr5vh414xzl43jp5cs39ayaaxpv78yyrp108"))

(define rust-objc2-app-kit-0.3.2
  (crate-source "objc2-app-kit" "0.3.2"
                "132ijwni8lsi8phq7wnmialkxp46zx998fns3zq5np0ya1mr77nl"))

(define rust-objc2-cloud-kit-0.3.2
  (crate-source "objc2-cloud-kit" "0.3.2"
                "0714xrydi9wvh25s2110sjfpx9mv4xs9p4ys71q8fhxvh3c79bbk"))

(define rust-objc2-core-data-0.3.2
  (crate-source "objc2-core-data" "0.3.2"
                "1ylqsa6hpma7k4090pkil8b7c0i8dcxnh46zwhnfidgv7rjjlh0b"))

(define rust-objc2-core-foundation-0.3.2
  (crate-source "objc2-core-foundation" "0.3.2"
                "0dnmg7606n4zifyjw4ff554xvjmi256cs8fpgpdmr91gckc0s61a"))

(define rust-objc2-core-graphics-0.3.2
  (crate-source "objc2-core-graphics" "0.3.2"
                "01x8413pxq0m5rwidlaczni8v5cz9dc3xqzq8l9zlpl9cv8cj8p0"))

(define rust-objc2-core-image-0.3.2
  (crate-source "objc2-core-image" "0.3.2"
                "01phi7cx2k32a8x45qr0y1623l2b8gg764c6isgj15rbinrn7mg5"))

(define rust-objc2-core-location-0.3.2
  (crate-source "objc2-core-location" "0.3.2"
                "02908pp1knq64wjq07zd6q2z77qppdpd7l2z0by77jabw8a74d6a"))

(define rust-objc2-core-text-0.3.2
  (crate-source "objc2-core-text" "0.3.2"
                "0bfrzqxhgh4y1imk1bb9g0v28g0frigls6hnc942npfj93xhvphc"))

(define rust-objc2-encode-4.1.0
  (crate-source "objc2-encode" "4.1.0"
                "0cqckp4cpf68mxyc2zgnazj8klv0z395nsgbafa61cjgsyyan9gg"))

(define rust-objc2-exception-helper-0.1.1
  (crate-source "objc2-exception-helper" "0.1.1"
                "12nrg6fhhp2rzmnym6s37h7w9v9sa9wbaixvfsq3axrdnzxwb8f7"))

(define rust-objc2-foundation-0.3.2
  (crate-source "objc2-foundation" "0.3.2"
                "0wijkxzzvw2xkzssds3fj8279cbykz2rz9agxf6qh7y2agpsvq73"))

(define rust-objc2-io-surface-0.3.2
  (crate-source "objc2-io-surface" "0.3.2"
                "07fqx4fmwydf2arrc4xs4awv7zyzzxh60fyqdfmrpm9n148qh1qq"))

(define rust-objc2-quartz-core-0.3.2
  (crate-source "objc2-quartz-core" "0.3.2"
                "07vzaf6y1lk7zygkgvpp23mm19ipdm9yq8af22gvywdkaa23bhcn"))

(define rust-objc2-ui-kit-0.3.2
  (crate-source "objc2-ui-kit" "0.3.2"
                "08mbgqg8pffclyxpz2lr8r1fv8wn2i4m1k6bk1s5fvy06f766zfq"))

(define rust-objc2-user-notifications-0.3.2
  (crate-source "objc2-user-notifications" "0.3.2"
                "0gk1frfj875pkbz3ncs8swvjgdipz3vwq5l42vd3rxzypf615ycx"))

(define rust-objc2-web-kit-0.3.2
  (crate-source "objc2-web-kit" "0.3.2"
                "0zqyflb4r2igpg5s48fmjbcajikvdbwpm7fzf3s3qhqck2msmrdj"))

(define rust-oid-registry-0.8.1
  (crate-source "oid-registry" "0.8.1"
                "1dxm6qkkkk4dq3ln1v83d80k8bvicm6mspsxrj3n06yy7pzhrx0j"))

(define rust-once-cell-1.21.4
  (crate-source "once_cell" "1.21.4"
                "0l1v676wf71kjg2khch4dphwh1jp3291ffiymr2mvy1kxd5kwz4z"))

(define rust-option-ext-0.2.0
  (crate-source "option-ext" "0.2.0"
                "0zbf7cx8ib99frnlanpyikm1bx8qn8x602sw1n7bg6p9x94lyx04"))

(define rust-pango-0.22.9
  (crate-source "pango" "0.22.9"
                "1yjf5rvzkjq3bqkyrrfw4pkrdiwqkggz39jhv4mw9qc2ppdj480b"))

(define rust-pango-sys-0.22.11
  (crate-source "pango-sys" "0.22.11"
                "0pwmwkpwbw85ind1fmyf1m8cx0j3l4c1hp1i0fbw9r6dnsyyfsyx"))

(define rust-parking-2.2.1
  (crate-source "parking" "2.2.1"
                "1fnfgmzkfpjd69v4j9x737b1k8pnn054bvzcn5dm3pkgq595d3gk"))

(define rust-parking-lot-0.12.5
  (crate-source "parking_lot" "0.12.5"
                "06jsqh9aqmc94j2rlm8gpccilqm6bskbd67zf6ypfc0f4m9p91ck"))

(define rust-parking-lot-core-0.9.12
  (crate-source "parking_lot_core" "0.9.12"
                "1hb4rggy70fwa1w9nb0svbyflzdc69h047482v2z3sx2hmcnh896"))

(define rust-pem-4.0.1
  (crate-source "pem" "4.0.1"
                "0q1mn3mfg4m0dkxm4wni9iwdkw7pv2gghhbnrprj54l79a8zfqi5"))

(define rust-percent-encoding-2.3.2
  (crate-source "percent-encoding" "2.3.2"
                "083jv1ai930azvawz2khv7w73xh8mnylk7i578cifndjn5y64kwv"))

(define rust-phf-0.14.0
  (crate-source "phf" "0.14.0"
                "1xm2nbg5c59b5wvvv4v3sd3sknrlg2z17bkzk440p2090dw7h0q1"))

(define rust-phf-codegen-0.14.0
  (crate-source "phf_codegen" "0.14.0"
                "1zkgzi52lx4r968cmg3ciqfs40raxy17k2fnxbmzsxpv22jqbda1"))

(define rust-phf-generator-0.14.0
  (crate-source "phf_generator" "0.14.0"
                "003i8qw6ghkcvs6bmxdhnq1a1kmpwbciakazjsybx8fmb44jxdmf"))

(define rust-phf-macros-0.14.0
  (crate-source "phf_macros" "0.14.0"
                "11g0wm4xric3nf9b9czpign7svk94ik0qq6s61vd496l4v5d1a2z"))

(define rust-phf-shared-0.14.0
  (crate-source "phf_shared" "0.14.0"
                "12dalcsaq83pfydhq81195aal0ld9vdx3swz6kk9ncfrw8kr1zf6"))

(define rust-pin-project-lite-0.2.19
  (crate-source "pin-project-lite" "0.2.19"
                "1zhg936sbx39c5mxhs1y9b2xdg3wd2bfxmzzyb9and0v0bawh87i"))

(define rust-pkg-config-0.3.34
  (crate-source "pkg-config" "0.3.34"
                "0j05h08nzg0q8rf6lzw7nry0b7kn7x97vc9n4hwrl52fqzxn9d7n"))

(define rust-plist-1.10.5
  (crate-source "plist" "1.10.5"
                "02lsl6d6n4gpd3k7g2p49h775kyavi051892d573gi5wgds44ynb"))

(define rust-png-0.18.1
  (crate-source "png" "0.18.1"
                "0qca282xp8a6d7mikxrwji3f52mjn4vnqxz2v9iz5adj665rnxk0"))

(define rust-potential-utf-0.1.6
  (crate-source "potential_utf" "0.1.6"
                "0qbndl2fpphq7mph41m11vaixs05xrh1s451wxlgap4fdnybjgnq"))

(define rust-powerfmt-0.2.1
  (crate-source "powerfmt" "0.2.1"
                "0n293rvnpisjmxdqhq6zmrvcdql7j1c4zrcy5053vrv5x6wr8qsa"))

(define rust-precomputed-hash-0.1.1
  (crate-source "precomputed-hash" "0.1.1"
                "075k9bfy39jhs53cb2fpb9klfakx2glxnf28zdw08ws6lgpq6lwj"))

(define rust-proc-macro-crate-3.5.0
  (crate-source "proc-macro-crate" "3.5.0"
                "0kv1g1d1zjwxlgcaba2qlshzyy32j03xic8rskqlcr5mnblsfyz6"))

(define rust-proc-macro2-1.0.107
  (crate-source "proc-macro2" "1.0.107"
                "1nb6ly8kp65f724kj73ippc7lvydss24sm2vagk6qpklpg4pwplq"))

(define rust-quick-xml-0.42.0
  (crate-source "quick-xml" "0.42.0"
                "16syc42bb82hijgqg936mnwiz74x2m3zyipvschj77crvxzigca1"))

(define rust-quote-1.0.47
  (crate-source "quote" "1.0.47"
                "00ch0yyzvv6s671ik0kcsbw8nigdaj2g3fr61kcahwx48aqlvgqz"))

(define rust-r-efi-5.3.0
  (crate-source "r-efi" "5.3.0"
                "03sbfm3g7myvzyylff6qaxk4z6fy76yv860yy66jiswc2m6b7kb9"))

(define rust-r-efi-7.2.0
  (crate-source "r-efi" "7.2.0"
                "1i3if0m28dp9i3y941qkiprhxbvqj5y7h65sd71kcsg94xxxwplq"))

(define rust-raw-window-handle-0.6.2
  (crate-source "raw-window-handle" "0.6.2"
                "0ff5c648hncwx7hm2a8fqgqlbvbl4xawb6v3xxv9wkpjyrr5arr0"))

(define rust-rcgen-0.14.12
  (crate-source "rcgen" "0.14.12"
                "0kkjivdbygj54jj5h79q3nfq3v0k5ar2z9lqyx19paaglb148g2q"))

(define rust-redox-syscall-0.5.18
  (crate-source "redox_syscall" "0.5.18"
                "0b9n38zsxylql36vybw18if68yc9jczxmbyzdwyhb9sifmag4azd"))

(define rust-redox-users-0.5.3
  (crate-source "redox_users" "0.5.3"
                "1h4g0g0zlyvqf40kf420812bcw5g9gqvjrqc9cly2yhszz06bp30"))

(define rust-regex-1.13.2
  (crate-source "regex" "1.13.2"
                "0mq8jm4w2by1xsxwh8s04xqqyamzj4bn0khvm99yf4lccc7ay1wq"))

(define rust-regex-automata-0.4.19
  (crate-source "regex-automata" "0.4.19"
                "0n0i8kyv1lbpvb1i6a5x7mrybaml5q8p680s19m50mzlgpq0xmj1"))

(define rust-regex-syntax-0.8.12
  (crate-source "regex-syntax" "0.8.12"
                "1xplhpgv7827jixdkhh17y899s8irsh5hwmrrb1y9898d9p080nr"))

(define rust-reqwest-0.13.5
  (crate-source "reqwest" "0.13.5"
                "0ac0n0g7xaffc6q3dhn9rixr4h1f0h7533l1smrxv1n1bjkwz88n"))

(define rust-ring-0.17.14
  (crate-source "ring" "0.17.14"
                "1dw32gv19ccq4hsx3ribhpdzri1vnrlcfqb2vj41xn4l49n9ws54"))

(define rust-rustc-hash-2.1.5
  (crate-source "rustc-hash" "2.1.5"
                "1gzzk2dqja2fvpbpraf7mfv11hrb95ilw2r2iq6hr0xmckzlpwra"))

(define rust-rustc-version-0.4.1
  (crate-source "rustc_version" "0.4.1"
                "14lvdsmr5si5qbqzrajgb6vfn69k0sfygrvfvr2mps26xwi3mjyg"))

(define rust-rusticata-macros-4.1.0
  (crate-source "rusticata-macros" "4.1.0"
                "0ch67lljmgl5pfrlb90bl5kkp2x6yby1qaxnpnd0p5g9xjkc9w7s"))

(define rust-rustls-0.23.49
  (crate-source "rustls" "0.23.49"
                "07y1psv5wmsissblqkid6vmzhrfyxjiiqclzkjsaawjc8ag5cl2g"))

(define rust-rustls-pki-types-1.16.0
  (crate-source "rustls-pki-types" "1.16.0"
                "1yv38vs71zaxmmx8cx0w8gm0sgi5yn96bzqw3z3dh1kvvvvkabqh"))

(define rust-rustls-webpki-0.103.17
  (crate-source "rustls-webpki" "0.103.17"
                "1m9zhn7hxx8xkn16833cd6634z6l045rf72sr8zq453wi057d873"))

(define rust-rustversion-1.0.23
  (crate-source "rustversion" "1.0.23"
                "07z2a843fs80fawwflj9jwn49k9b0bd0dhhbvy0ar69vaxd72m6g"))

(define rust-same-file-1.0.6
  (crate-source "same-file" "1.0.6"
                "00h5j1w87dmhnvbv9l8bic3y7xxsnjmssvifw2ayvgx9mb1ivz4k"))

(define rust-schemars-0.8.22
  (crate-source "schemars" "0.8.22"
                "05an9nbi18ynyxv1rjmwbg6j08j0496hd64mjggh53mwp3hjmgrz"))

(define rust-schemars-derive-0.8.22
  (crate-source "schemars_derive" "0.8.22"
                "0kakyzrp5801s4i043l4ilv96lzimnlh01pap958h66n99w6bqij"))

(define rust-scopeguard-1.2.0
  (crate-source "scopeguard" "1.2.0"
                "0jcz9sd47zlsgcnm1hdw0664krxwb5gczlif4qngj2aif8vky54l"))

(define rust-selectors-0.41.0
  (crate-source "selectors" "0.41.0"
                "19lizp22zri2dp2cc0640q1gdvmwpm4qlkl8zy4c4v2am6zaw8l3"))

(define rust-semver-1.0.28
  (crate-source "semver" "1.0.28"
                "1kaimrpy876bcgi8bfj0qqfxk77zm9iz2zhn1hp9hj685z854y4a"))

(define rust-serde-1.0.230
  (crate-source "serde" "1.0.230"
                "1agphjlp1ay4cakcyjnniwpyc3kn3k980d3p1k771rqyc2sahdw4"))

(define rust-serde-core-1.0.230
  (crate-source "serde_core" "1.0.230"
                "0a4xgplrx7pi5c4bhr68cgkfw90n9xg6jscnv78kin5hv7sbil8h"))

(define rust-serde-derive-1.0.230
  (crate-source "serde_derive" "1.0.230"
                "0pmqrwi79ni485v1cm8pai5qyvg9kcydapahy2qij7rx9akprbmh"))

(define rust-serde-derive-internals-0.29.1
  (crate-source "serde_derive_internals" "0.29.1"
                "04g7macx819vbnxhi52cx0nhxi56xlhrybgwybyy7fb9m4h6mlhq"))

(define rust-serde-json-1.0.157
  (crate-source "serde_json" "1.0.157"
                "1k5rgrb1glikgq6gqn0lb9zgmj6v6gc1wp5px74xyn2bhpbhgg6y"))

(define rust-serde-repr-0.1.21
  (crate-source "serde_repr" "0.1.21"
                "01l987ghc17h1y9cf9xbzmcs77575mbrjf4ca2h70g15vqlicfwd"))

(define rust-serde-spanned-1.1.3
  (crate-source "serde_spanned" "1.1.3"
                "10mpm2i41lx4jnp530fjk942myplsibbm302mx8cawcl6q57w64w"))

(define rust-serde-untagged-0.1.9
  (crate-source "serde-untagged" "0.1.9"
                "0n2hdjzas7w949klw1rpfzmpc9sm4sz9sa664jz969id9a5g9ypr"))

(define rust-serde-with-3.25.0
  (crate-source "serde_with" "3.25.0"
                "011jkcad8gajblpxvr9j3w97w3q4ddmhy9dm75j3vrisr6kirjsn"))

(define rust-serde-with-macros-3.25.0
  (crate-source "serde_with_macros" "3.25.0"
                "07xk4v7522rblqs3297937grndkwphi6ijl6jmywggjbhry5mwfg"))

(define rust-serialize-to-javascript-0.1.2
  (crate-source "serialize-to-javascript" "0.1.2"
                "1ignjbylp82s9pyhrmb0f26mjzwvpqr6qc6zgjvwv5x10xm6dwq4"))

(define rust-serialize-to-javascript-impl-0.1.2
  (crate-source "serialize-to-javascript-impl" "0.1.2"
                "0pdpclvrpw377s64q2vdk9ia8n6nywg6w2w6yw56fvciq0ry0bkp"))

(define rust-servo-arc-0.5.0
  (crate-source "servo_arc" "0.5.0"
                "165isdkb4smi9wa5mc127ykbzwh2a51nzr7nma884kf3kr8ypv5l"))

(define rust-sha2-0.10.9
  (crate-source "sha2" "0.10.9"
                "10xjj843v31ghsksd9sl9y12qfc48157j1xpb8v1ml39jy0psl57"
                #:snippet '(delete-file-recursively "tests")))

(define rust-sha2-0.11.3
  (crate-source "sha2" "0.11.3"
                "072jwg7zdqv4b9v2mlprss2idxmwijcgq8s4hfzn8a6563a86042"
                #:snippet '(delete-file-recursively "tests")))

(define rust-shlex-2.0.1
  (crate-source "shlex" "2.0.1"
                "1fjsll1cd7d2bcpdij9kd6w62rpbc7qqzvydvs021vsmr1cxvypq"))

(define rust-signal-hook-registry-1.4.9
  (crate-source "signal-hook-registry" "1.4.9"
                "0d4ah2is73j02mc6n1p738i2r6mjlwx85wp040icv4fjln1qjs78"))

(define rust-simd-adler32-0.3.10
  (crate-source "simd-adler32" "0.3.10"
                "1sny4y2qa5mwyxx5x59ln2p02vsdh92004njlslnx98imjc9489s"))

(define rust-siphasher-1.0.5
  (crate-source "siphasher" "1.0.5"
                "0kj5d26zx3f40r83h0p6zjsypiaqcmkcxnl3a1vy9dmjbnh6ifal"))

(define rust-slab-0.4.12
  (crate-source "slab" "0.4.12"
                "1xcwik6s6zbd3lf51kkrcicdq2j4c1fw0yjdai2apy9467i0sy8c"))

(define rust-smallvec-1.16.6
  (crate-source "smallvec" "1.16.6"
                "0nbvgy2346gisl3kj8hh2dxvplhgzysx2mgcj2frbpnm6ljm8i1j"))

(define rust-socket2-0.6.7
  (crate-source "socket2" "0.6.7"
                "0yzi6daanzgjs1z9gdjzq0qp01v1x553323qbywxq3zcsfvfr0kc"))

(define rust-soup3-0.9.0
  (crate-source "soup3" "0.9.0"
                "0alnb9h78786wh5cc8y2ks85n76n0ify2dykxww2ac3dzxcqplwj"))

(define rust-soup3-sys-0.9.0
  (crate-source "soup3-sys" "0.9.0"
                "1slvdxd7zmmvsbb6xbr1vpy4avdmfdcw737zg0xzh1mv4m9d5mbr"))

(define rust-stable-deref-trait-1.2.1
  (crate-source "stable_deref_trait" "1.2.1"
                "15h5h73ppqyhdhx6ywxfj88azmrpml9gl6zp3pwy2malqa6vxqkc"))

(define rust-static-vcruntime-3.0.0
  (crate-source "static_vcruntime" "3.0.0"
                "1dzv7w177nr9lqzmss4nxm6z3z57dh3xz7mv48jj62cvhnhqjxgz"))

(define rust-string-cache-0.11.0
  (crate-source "string_cache" "0.11.0"
                "1riqc0b884qsq325zdn1zlxddsmfmzd2acjckpibpw5kx3dsba7z"))

(define rust-string-cache-codegen-0.11.2
  (crate-source "string_cache_codegen" "0.11.2"
                "1p3f1s6jca91g0xz5hbiqf27a1czblhfqxm92wv6nqj7bvvwv3cj"))

(define rust-strsim-0.11.1
  (crate-source "strsim" "0.11.1"
                "0kzvqlw8hxqb7y598w1s0hxlnmi84sg5vsipp3yg5na5d1rvba3x"))

(define rust-subtle-2.6.1
  (crate-source "subtle" "2.6.1"
                "14ijxaymghbl1p0wql9cib5zlwiina7kall6w7g89csprkgbvhhk"))

(define rust-swift-rs-1.0.9
  (crate-source "swift-rs" "1.0.9"
                "1nddxzzzh4pwiray27839nxiybwhdhjrgxdgwj7311fkdw3qgzff"))

(define rust-syn-2.0.119
  (crate-source "syn" "2.0.119"
                "15vjy620l91a3q4n4f4gzhnflmdr6pnm38v2m6cpk86i8av32a47"))

(define rust-syn-3.0.10
  (crate-source "syn" "3.0.10"
                "0ygaz8ccgap0vb0faifk1xv1p2sayg490r038fab1c57lfzcrsaa"))

(define rust-sync-wrapper-1.0.3
  (crate-source "sync_wrapper" "1.0.3"
                "1fxfym3nxfiywj6kfihg67m2pa8sbjgb8qnija1rnccrk2gybqiq"))

(define rust-synstructure-0.13.2
  (crate-source "synstructure" "0.13.2"
                "1lh9lx3r3jb18f8sbj29am5hm9jymvbwh6jb1izsnnxgvgrp12kj"))

(define rust-synstructure-0.14.0
  (crate-source "synstructure" "0.14.0"
                "00kzyz38xqvs7x1dn6rp64y0ckly4m7ywf3qk3qkgqfzs3nh85wh"))

(define rust-system-deps-7.0.8
  (crate-source "system-deps" "7.0.8"
                "1rwnfw9dm6ck65a7lfjfpn2c91gwj88brz2i09z3fdbknvz3asir"))

(define rust-system-deps-9.0.1
  (crate-source "system-deps" "9.0.1"
                "0zf60c6fww4mjljs1di39rf13qrv2sqfw3iy6khdaqdcib9ilmfv"
                #:snippet '(delete-file-recursively "src/tests")))

(define rust-tao-0.38.0
  (crate-source "tao" "0.38.0"
                "1dz768wncnc35n012s19k42fxkhpy7w5m0pspn7n8n5nzypnb1q1"))

(define rust-tao-macros-0.1.4
  (crate-source "tao-macros" "0.1.4"
                "0jaqpl3n2xsdwzrabcnyg30wjspi8mcpk8ahc7d4am8mk5nynzjz"))

(define rust-target-lexicon-0.13.5
  (crate-source "target-lexicon" "0.13.5"
                "1jm6lmf9hsn7ri2d6v9gg6fy24lylhskh6pbxh71f82wdxd97dmd"))

(define rust-tauri-2.13.1
  (crate-source "tauri" "2.13.1"
                "1kr0sadcadszqd5fzg42mw6zklax1cgy9js8g1lng91vhah408gk"))

(define rust-tauri-build-2.8.1
  (crate-source "tauri-build" "2.8.1"
                "1hdrdb3j846lciiq81dgkrv22v2wrqcj1cx4k9kw6nby5qgdb5x7"))

(define rust-tauri-codegen-2.8.1
  (crate-source "tauri-codegen" "2.8.1"
                "16dqz8d41hin3nzjyz887srna44b6y84d6lbr373pqir1vzhi2cw"))

(define rust-tauri-macros-2.8.1
  (crate-source "tauri-macros" "2.8.1"
                "0whqbvhmd2c4myk5sl5v4w813j1aj94d9235vgz0gszw6hpdbrc7"))

(define rust-tauri-runtime-2.13.1
  (crate-source "tauri-runtime" "2.13.1"
                "1qr3fjfjdnjlb81wyhj7sacgpz8kl6gk53fdk7b0nly3pi2sm5rv"))

(define rust-tauri-runtime-wry-2.14.0
  (crate-source "tauri-runtime-wry" "2.14.0"
                "067iv88mzdhp1a0bvqh5zflssv3pjr648y9ym2kjsz5kkqyfnmfb"))

(define rust-tauri-utils-2.11.1
  (crate-source "tauri-utils" "2.11.1"
                "0590nr582p26cpgjqiwhwhpk8ldv4vi58px2d9hiwkwcdd1y9aq8"))

(define rust-tauri-winres-0.3.7
  (crate-source "tauri-winres" "0.3.7"
                "15ppnvyqwx1vbp215vm181bivrmd31zpivqm5xkcm9km8j8bcay5"))

(define rust-tendril-0.5.1
  (crate-source "tendril" "0.5.1"
                "023v11ndbqc2181v1p1dfwggvsjw9zm17hdikg856fjvkiq59vaz"))

(define rust-thiserror-1.0.69
  (crate-source "thiserror" "1.0.69"
                "0lizjay08agcr5hs9yfzzj6axs53a2rgx070a1dsi3jpkcrzbamn"))

(define rust-thiserror-2.0.21
  (crate-source "thiserror" "2.0.21"
                "17hq1lh5dyr3bkc7zzjrbrp4qgkvhc48kgq1n5fdxkindaw2rr89"))

(define rust-thiserror-impl-1.0.69
  (crate-source "thiserror-impl" "1.0.69"
                "1h84fmn2nai41cxbhk6pqf46bxqq1b344v8yz089w1chzi76rvjg"))

(define rust-thiserror-impl-2.0.21
  (crate-source "thiserror-impl" "2.0.21"
                "0945n8agp7kg6n6b35yyjb4g5xv2q22vrw15h6jj1nw76a99flgy"))

(define rust-time-0.3.55
  (crate-source "time" "0.3.55"
                "0d6iyws47z50zlksf5m3cflxvjrcgfhjglhn112gmpahxjappf6d"))

(define rust-time-core-0.1.9
  (crate-source "time-core" "0.1.9"
                "028ix0ax7ixp1h1k5zsqwgw85w6y1q32irslma7ci6ddd5kr074y"))

(define rust-time-macros-0.2.32
  (crate-source "time-macros" "0.2.32"
                "11gdd3b81mj8i0h114qfjjzm8j2rz2mhr9byr0ksjbldli196s3y"))

(define rust-tinystr-0.8.5
  (crate-source "tinystr" "0.8.5"
                "06l0g5wy57a43bd1qvk92xd5dpnz3qk949vbx3wmhk8m73141j5b"))

(define rust-tokio-1.54.2
  (crate-source "tokio" "1.54.2"
                "04kksrh2zimyd0177vb379h8v26aqd35y5jiv62mvhl69qyjsw7p"))

(define rust-tokio-macros-2.7.2
  (crate-source "tokio-macros" "2.7.2"
                "03kvy2r5gr4zccm4vdx8vvv3q69kbjc1b006rs11aibz74m3lxvq"))

(define rust-tokio-rustls-0.26.6
  (crate-source "tokio-rustls" "0.26.6"
                "1nq5s413p6hkwrgjrpag1gi2mnjajpbszqhmhbpnkmfdq9w2dk69"))

(define rust-tokio-util-0.7.20
  (crate-source "tokio-util" "0.7.20"
                "0jwagxx9vr940rlxjh0y7zimd2cbxqbjym5nz73byvm93d2wyr74"))

(define rust-toml-1.2.3+spec-1.1.0
  (crate-source "toml" "1.2.3+spec-1.1.0"
                "0wyhhdmlk1ynnja8azr2pd92x7pvyglpdzl9xr1zmhc5jipg5c96"))

(define rust-toml-datetime-1.1.3+spec-1.1.0
  (crate-source "toml_datetime" "1.1.3+spec-1.1.0"
                "0jbfdgsl0vw6f394cifqm62d8q0aiiima891v2i7c8fdhg42agqp"))

(define rust-toml-edit-0.25.22+spec-1.1.0
  (crate-source "toml_edit" "0.25.22+spec-1.1.0"
                "0ycaf19fl7pasjx0bfjpin4bahjg96fmjd9khchy5a9h88bjz7kb"))

(define rust-toml-parser-1.1.7+spec-1.1.0
  (crate-source "toml_parser" "1.1.7+spec-1.1.0"
                "06j3yfigg3h1jyxhcyf8vqrb3xbrc5p35a4ipp1nd5ws0ip8vchb"))

(define rust-toml-writer-1.2.0+spec-1.1.0
  (crate-source "toml_writer" "1.2.0+spec-1.1.0"
                "0fp14qh313y31pqddn2bhk01l7ygx70f9fxfhgpma77i01vvp780"))

(define rust-tower-0.5.3
  (crate-source "tower" "0.5.3"
                "1m5i3a2z1sgs8nnz1hgfq2nr4clpdmizlp1d9qsg358ma5iyzrgb"))

(define rust-tower-http-0.6.11
  (crate-source "tower-http" "0.6.11"
                "0h08wjgs3hwnq11iwwzlmnabn1h4cl0fzd48svaccvqffkiggz2c"))

(define rust-tower-layer-0.3.3
  (crate-source "tower-layer" "0.3.3"
                "03kq92fdzxin51w8iqix06dcfgydyvx7yr6izjq0p626v9n2l70j"))

(define rust-tower-service-0.3.3
  (crate-source "tower-service" "0.3.3"
                "1hzfkvkci33ra94xjx64vv3pp0sq346w06fpkcdwjcid7zhvdycd"))

(define rust-tracing-0.1.45
  (crate-source "tracing" "0.1.45"
                "0xqysxc81vwqnfxmvj0bvdhn8qcbnjyfzvv78hnspc9j731w8qcj"))

(define rust-tracing-core-0.1.37
  (crate-source "tracing-core" "0.1.37"
                "0prisppgkkpsrby6rdzb4llgzb64yvllamxknpnd09198jnnikim"))

(define rust-try-lock-0.2.5
  (crate-source "try-lock" "0.2.5"
                "0jqijrrvm1pyq34zn1jmy2vihd4jcrjlvsh4alkjahhssjnsn8g4"))

(define rust-typeid-1.0.3
  (crate-source "typeid" "1.0.3"
                "0727ypay2p6mlw72gz3yxkqayzdmjckw46sxqpaj08v0b0r64zdw"))

(define rust-typenum-1.20.1
  (crate-source "typenum" "1.20.1"
                "086s9ly0906kw5yw41249fba97w5zfxf03pyfwdkffvcprqfixdn"))

(define rust-unicode-ident-1.0.27
  (crate-source "unicode-ident" "1.0.27"
                "0qv54hz0sxmspjyr162z3435pnyylzjjhx3j4k1s359pqgb59ix2"))

(define rust-unicode-segmentation-1.14.0
  (crate-source "unicode-segmentation" "1.14.0"
                "1p4dvyvlrnr8fpsbzmbgw9vz3h29ijdzx2vj42rwkj58yz5rnc4d"))

(define rust-untrusted-0.9.0
  (crate-source "untrusted" "0.9.0"
                "1ha7ib98vkc538x0z60gfn0fc5whqdd85mb87dvisdcaifi6vjwf"
                #:snippet '(delete-file-recursively "mk")))

(define rust-url-2.5.9
  (crate-source "url" "2.5.9"
                "06ivkcv3ljdrp34vlr8n2byyzk7m43q4r3g8ggqhwb5lgd0d437h"))

(define rust-urlpattern-0.6.0
  (crate-source "urlpattern" "0.6.0"
                "0jwhwydbsn06rc6h84p8zrfv4xkhfnx6ff4shw8m456cyh7ga5nz"))

(define rust-utf-types-1.0.0
  (crate-source "utf_types" "1.0.0"
                "1dhbsnxfxxbg9a13anjfax5i7jyd51nkngs5g1r3c2lqhr944frs"))

(define rust-utf8-iter-1.1.0
  (crate-source "utf8_iter" "1.1.0"
                "1w7d0f7xc46qfmb7m6zy5y6in1mblmzbhcyhx766zhkiwp9xjfxg"))

(define rust-uuid-1.29.3
  (crate-source "uuid" "1.29.3"
                "0r1v5bh3xrdqgrywfmg9yqplyjm018a5gs0345qvvx52zxfv251w"))

(define rust-version-check-0.9.5
  (crate-source "version_check" "0.9.5"
                "0nhhi4i5x89gm911azqbn7avs9mdacw2i3vcz3cnmz3mv4rqz4hb"))

(define rust-version-compare-0.2.2
  (crate-source "version-compare" "0.2.2"
                "1ja8dvcixaw8ixvs2zlxbfj45ifswjm1panwqcgcmi9fkqs1yjhd"))

(define rust-vswhom-0.1.0
  (crate-source "vswhom" "0.1.0"
                "12v0fjjzxdc3y5c0lcwycfhphz7zf2s06hl5krwhawah0xzrp5xy"
                #:snippet '(delete-file "gh_rsa.enc")))

(define rust-vswhom-sys-0.1.3
  (crate-source "vswhom-sys" "0.1.3"
                "0l0i4fijapsybmfckfqh53yqxsg0bm5ikja6vz8ngw0zpm67w1pv"
                #:snippet '(delete-file "gh_rsa.enc")))

(define rust-walkdir-2.5.1
  (crate-source "walkdir" "2.5.1"
                "00sl8ykyfwcpr9xwdjh1nawdkjhz0238a398h94n1i2jfidjjbml"))

(define rust-want-0.3.2
  (crate-source "want" "0.3.2"
                "02zdlaqarwm9x3z1l0vm61mv8f6mv0kp4izgnxlfibqhv46xsk7c"))

(define rust-wasi-0.11.1+wasi-snapshot-preview1
  (crate-source "wasi" "0.11.1+wasi-snapshot-preview1"
                "0jx49r7nbkbhyfrfyhz0bm4817yrnxgd3jiwwwfv0zl439jyrwyc"))

(define rust-wasip2-1.0.4+wasi-0.2.12
  (crate-source "wasip2" "1.0.4+wasi-0.2.12"
                "11wl7lqwq4pbmlmzr6n7bwz0hzy1z6sxc4554bkmrr86w4vznzmn"))

(define rust-wasm-bindgen-0.2.130
  (crate-source "wasm-bindgen" "0.2.130"
                "071xi9mqha1vdrxsjgndjgcf0azkl8g5yahkn2qbiiynvla1q650"))

(define rust-wasm-bindgen-futures-0.4.80
  (crate-source "wasm-bindgen-futures" "0.4.80"
                "00f5mq5rx8wzbq98svcjbb4r79i7k15d08nb1kb8ldmmghrf052y"))

(define rust-wasm-bindgen-macro-0.2.130
  (crate-source "wasm-bindgen-macro" "0.2.130"
                "1ncfybmdiczbsjz8a257a13k8n7dnl15khvgjrkbzgcslc11m4vf"))

(define rust-wasm-bindgen-macro-support-0.2.130
  (crate-source "wasm-bindgen-macro-support" "0.2.130"
                "0fm58fh6gkhlmi15rhzvcgz35x5s6kkvi9ik3s1vsmg4h11bb91c"))

(define rust-wasm-bindgen-shared-0.2.130
  (crate-source "wasm-bindgen-shared" "0.2.130"
                "17iq85zyk1z7hq533c0apj5ix0y0ks35fbszxv31cl3jk0vrq7rv"))

(define rust-wasm-streams-0.5.0
  (crate-source "wasm-streams" "0.5.0"
                "1fqbcx33w8ys5i5dv3p28a82g4yiclmhn80fcfp137kwa7vc87lx"))

(define rust-web-atoms-0.3.0
  (crate-source "web_atoms" "0.3.0"
                "1nhabj2iyq7dmhpn5581qzhsgil9wcknydxp6si8ni4hi066cwkm"))

(define rust-web-sys-0.3.107
  (crate-source "web-sys" "0.3.107"
                "125b0y934gyfwjkd60wnqjf2irmx250dar6vwinhzv7mdxcpklfp"))

(define rust-web-time-1.1.0
  (crate-source "web-time" "1.1.0"
                "1fx05yqx83dhx628wb70fyy10yjfq1jpl20qfqhdkymi13rq0ras"))

(define rust-webkit2gtk-3.1.0
  (crate-source "webkit2gtk" "3.1.0"
                "1j73xvnsr3ifxx2yvfghlszqyhh92mvxnyz916w2bkz39mh2diln"))

(define rust-webkit2gtk-sys-3.1.0
  (crate-source "webkit2gtk-sys" "3.1.0"
                "0nx963r2f969mzrrsd2g369z4a3x0qh3422vlg3jrasndpc7sw4r"))

(define rust-webpki-roots-1.0.12
  (crate-source "webpki-roots" "1.0.12"
                "15qjddsxq07bvzb8456m3r5zazp71slqsb9ck4f73a0n3hqcjrbj"))

(define rust-webview2-com-0.39.1
  (crate-source "webview2-com" "0.39.1"
                "1rnplwvyqnzpi8sif69g2f1if7clp3dw2m1nrc6y3kh4lykzr29z"))

(define rust-webview2-com-macros-0.8.1
  (crate-source "webview2-com-macros" "0.8.1"
                "0m4vkg7pgcwv3743ka9hgp3ywszrwv6x8g425dxkck4inv0j3ab7"))

(define rust-webview2-com-sys-0.39.1
  (crate-source "webview2-com-sys" "0.39.1"
                "1yzdxgnwgqmwsqlp3r4d487ckf2ph4bx3nakb03dc5sifwr7385k"))

(define rust-winapi-0.3.9
  (crate-source "winapi" "0.3.9"
                "06gl025x418lchw1wxj64ycr7gha83m44cjr5sarhynd9xkrm0sw"))

(define rust-winapi-i686-pc-windows-gnu-0.4.0
  (crate-source "winapi-i686-pc-windows-gnu" "0.4.0"
                "1dmpa6mvcvzz16zg6d5vrfy4bxgg541wxrcip7cnshi06v38ffxc"
                #:snippet '(delete-file-recursively "lib")))

(define rust-winapi-util-0.1.11
  (crate-source "winapi-util" "0.1.11"
                "08hdl7mkll7pz8whg869h58c1r9y7in0w0pk8fm24qc77k0b39y2"))

(define rust-winapi-x86-64-pc-windows-gnu-0.4.0
  (crate-source "winapi-x86_64-pc-windows-gnu" "0.4.0"
                "0gqq64czqb64kskjryj8isp62m2sgvx25yyj3kpc2myh85w24bki"
                #:snippet '(delete-file-recursively "lib")))

(define rust-window-vibrancy-0.8.1
  (crate-source "window-vibrancy" "0.8.1"
                "102m5cs9ybm1fvykvrm4mq78h56qqj5655mkpbcsyb24rb5527hi"))

(define rust-windows-0.62.2
  (crate-source "windows" "0.62.2"
                "10457l9ihrbw8j79z2v4plyjxkf6xvb5npd0lqwmkh702gpaszsj"))

(define rust-windows-aarch64-gnullvm-0.42.2
  (crate-source "windows_aarch64_gnullvm" "0.42.2"
                "1y4q0qmvl0lvp7syxvfykafvmwal5hrjb4fmv04bqs0bawc52yjr"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-aarch64-gnullvm-0.52.6
  (crate-source "windows_aarch64_gnullvm" "0.52.6"
                "1lrcq38cr2arvmz19v32qaggvj8bh1640mdm9c2fr877h0hn591j"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-aarch64-msvc-0.42.2
  (crate-source "windows_aarch64_msvc" "0.42.2"
                "0hsdikjl5sa1fva5qskpwlxzpc5q9l909fpl1w6yy1hglrj8i3p0"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-aarch64-msvc-0.52.6
  (crate-source "windows_aarch64_msvc" "0.52.6"
                "0sfl0nysnz32yyfh773hpi49b1q700ah6y7sacmjbqjjn5xjmv09"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-collections-0.3.2
  (crate-source "windows-collections" "0.3.2"
                "0436rjbkqn3j9m2v2lcmwwk0l3n2r57yvqb7fcy4m8d8y5ddkci3"))

(define rust-windows-core-0.62.2
  (crate-source "windows-core" "0.62.2"
                "1swxpv1a8qvn3bkxv8cn663238h2jccq35ff3nsj61jdsca3ms5q"))

(define rust-windows-future-0.3.2
  (crate-source "windows-future" "0.3.2"
                "1jq5qs2dwzf6rl60f8gr49z2mifxsrdh4y4yfdws467ya41gkmp1"))

(define rust-windows-i686-gnu-0.42.2
  (crate-source "windows_i686_gnu" "0.42.2"
                "0kx866dfrby88lqs9v1vgmrkk1z6af9lhaghh5maj7d4imyr47f6"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-i686-gnu-0.52.6
  (crate-source "windows_i686_gnu" "0.52.6"
                "02zspglbykh1jh9pi7gn8g1f97jh1rrccni9ivmrfbl0mgamm6wf"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-i686-gnullvm-0.52.6
  (crate-source "windows_i686_gnullvm" "0.52.6"
                "0rpdx1537mw6slcpqa0rm3qixmsb79nbhqy5fsm3q2q9ik9m5vhf"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-i686-msvc-0.42.2
  (crate-source "windows_i686_msvc" "0.42.2"
                "0q0h9m2aq1pygc199pa5jgc952qhcnf0zn688454i7v4xjv41n24"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-i686-msvc-0.52.6
  (crate-source "windows_i686_msvc" "0.52.6"
                "0rkcqmp4zzmfvrrrx01260q3xkpzi6fzi2x2pgdcdry50ny4h294"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-implement-0.60.2
  (crate-source "windows-implement" "0.60.2"
                "1psxhmklzcf3wjs4b8qb42qb6znvc142cb5pa74rsyxm1822wgh5"))

(define rust-windows-interface-0.59.3
  (crate-source "windows-interface" "0.59.3"
                "0n73cwrn4247d0axrk7gjp08p34x1723483jxjxjdfkh4m56qc9z"))

(define rust-windows-link-0.2.1
  (crate-source "windows-link" "0.2.1"
                "1rag186yfr3xx7piv5rg8b6im2dwcf8zldiflvb22xbzwli5507h"))

(define rust-windows-numerics-0.3.1
  (crate-source "windows-numerics" "0.3.1"
                "09hgbg8pf89r4090yyhh9q29ppi7yyxkgmga9ascshy19a240bkf"))

(define rust-windows-result-0.4.1
  (crate-source "windows-result" "0.4.1"
                "1d9yhmrmmfqh56zlj751s5wfm9a2aa7az9rd7nn5027nxa4zm0bp"))

(define rust-windows-strings-0.5.1
  (crate-source "windows-strings" "0.5.1"
                "14bhng9jqv4fyl7lqjz3az7vzh8pw0w4am49fsqgcz67d67x0dvq"))

(define rust-windows-sys-0.45.0
  (crate-source "windows-sys" "0.45.0"
                "1l36bcqm4g89pknfp8r9rl1w4bn017q6a8qlx8viv0xjxzjkna3m"))

(define rust-windows-sys-0.52.0
  (crate-source "windows-sys" "0.52.0"
                "0gd3v4ji88490zgb6b5mq5zgbvwv7zx1ibn8v3x83rwcdbryaar8"))

(define rust-windows-sys-0.61.2
  (crate-source "windows-sys" "0.61.2"
                "1z7k3y9b6b5h52kid57lvmvm05362zv1v8w0gc7xyv5xphlp44xf"))

(define rust-windows-targets-0.42.2
  (crate-source "windows-targets" "0.42.2"
                "0wfhnib2fisxlx8c507dbmh97kgij4r6kcxdi0f9nk6l1k080lcf"))

(define rust-windows-targets-0.52.6
  (crate-source "windows-targets" "0.52.6"
                "0wwrx625nwlfp7k93r2rra568gad1mwd888h1jwnl0vfg5r4ywlv"))

(define rust-windows-threading-0.2.1
  (crate-source "windows-threading" "0.2.1"
                "0dsvsy33vxs0153z4n39sqkzx382cjjkrd46rb3z3zfak5dvsj9r"))

(define rust-windows-version-0.1.7
  (crate-source "windows-version" "0.1.7"
                "0c9nnqpcq770977k77mw1p66gpw45khwhqkjdcrd1f89l4fhl1p4"))

(define rust-windows-x86-64-gnu-0.42.2
  (crate-source "windows_x86_64_gnu" "0.42.2"
                "0dnbf2xnp3xrvy8v9mgs3var4zq9v9yh9kv79035rdgyp2w15scd"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-x86-64-gnu-0.52.6
  (crate-source "windows_x86_64_gnu" "0.52.6"
                "0y0sifqcb56a56mvn7xjgs8g43p33mfqkd8wj1yhrgxzma05qyhl"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-x86-64-gnullvm-0.42.2
  (crate-source "windows_x86_64_gnullvm" "0.42.2"
                "18wl9r8qbsl475j39zvawlidp1bsbinliwfymr43fibdld31pm16"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-x86-64-gnullvm-0.52.6
  (crate-source "windows_x86_64_gnullvm" "0.52.6"
                "03gda7zjx1qh8k9nnlgb7m3w3s1xkysg55hkd1wjch8pqhyv5m94"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-x86-64-msvc-0.42.2
  (crate-source "windows_x86_64_msvc" "0.42.2"
                "1w5r0q0yzx827d10dpjza2ww0j8iajqhmb54s735hhaj66imvv4s"
                #:snippet '(delete-file-recursively "lib")))

(define rust-windows-x86-64-msvc-0.52.6
  (crate-source "windows_x86_64_msvc" "0.52.6"
                "1v7rb5cibyzx8vak29pdrk8nx9hycsjs4w0jgms08qk49jl6v7sq"
                #:snippet '(delete-file-recursively "lib")))

(define rust-winnow-1.0.5
  (crate-source "winnow" "1.0.5"
                "1vvs4zmisyxxp1igpjpi87z26d6wl3q98shcvx68gazhklcr6fwc"))

(define rust-winreg-0.56.0
  (crate-source "winreg" "0.56.0"
                "046a5jpvc0yzr9c0wgik743k6yalr2f0bchy4c0nz7sazyh34vvx"))

(define rust-wit-bindgen-0.57.1
  (crate-source "wit-bindgen" "0.57.1"
                "0vjk2jb593ri9k1aq4iqs2si9mrw5q46wxnn78im7hm7hx799gqy"
                #:snippet '(for-each delete-file
                                     (find-files "." "\\.(a|o|wasm)$"))))

(define rust-writeable-0.6.4
  (crate-source "writeable" "0.6.4"
                "1p3r4s4wbf3dksfpj3xyrn7id5p0f7r74mj6qx6ngjfd6cm2vn1s"))

(define rust-wry-0.58.2
  (crate-source "wry" "0.58.2"
                "0x57ng9wshc17gnmwp9facg5lkzipgw4ldnzrmx6zv54w0ydpym9"))

(define rust-x509-parser-0.18.1
  (crate-source "x509-parser" "0.18.1"
                "00jj31m702vxas7xs0vjn2863y7k4kp266w5q1ms0z85rrqhyfyl"
                #:snippet '(delete-file-recursively "assets")))

(define rust-yasna-0.6.0
  (crate-source "yasna" "0.6.0"
                "10l2y33yga5f05lhppmwg67fl72dsvj46s57wb44v6rbhmg7dxmm"))

(define rust-yoke-0.8.4
  (crate-source "yoke" "0.8.4"
                "1cs06ci8h7pdhr3wzwrnslmc0cb9fhd571awsbdvf063yvyg6zj1"))

(define rust-yoke-derive-0.8.4
  (crate-source "yoke-derive" "0.8.4"
                "0wbdvvdv9birwxrr9ynxj0k7as0f0ci7ihhck34yi09nvgibv3pc"))

(define rust-zerofrom-0.1.8
  (crate-source "zerofrom" "0.1.8"
                "0wjjdj7gdmd0iq91gzkxl7dlv0nhkk80l4bmdpzh3a1yh48mmh0f"))

(define rust-zerofrom-derive-0.1.8
  (crate-source "zerofrom-derive" "0.1.8"
                "0jhdy4p9c6ja3dynsdck14g2iilq8ai5ch6nsi455x67ys1lcnzp"))

(define rust-zeroize-1.9.2
  (crate-source "zeroize" "1.9.2"
                "1an5zxp4cnc9gz1zyygxylndsmvmkzagqjndlkma3aq5925gzk45"))

(define rust-zerotrie-0.2.5
  (crate-source "zerotrie" "0.2.5"
                "0gss16krjzk22m57dz5hkdjg99ibj6pa41qr68na7w1jpp1nk8jf"))

(define rust-zerovec-0.11.9
  (crate-source "zerovec" "0.11.9"
                "0h3amsfmvqx93grkpy576z5r7nwfxx9bvvd8gq66g8g9rycjg2pm"))

(define rust-zerovec-derive-0.11.7
  (crate-source "zerovec-derive" "0.11.7"
                "0ypr1gq2nvb4mvwawcgyknbn408dsjcy3qhsrllxjf3pykdksx63"))

(define rust-zlib-rs-0.6.10
  (crate-source "zlib-rs" "0.6.10"
                "057b5xl7fa58jc5h957ga8wbc85llykz9j52avprw09nfjzx0kky"))

(define rust-zmij-1.0.23
  (crate-source "zmij" "1.0.23"
                "06zwri21nnrl34rwinmvbciap8yk1mrl8qfg9pff7lgspc56sri9"))

(define-cargo-inputs lookup-cargo-inputs
                     (gbx =>
                          (list rust-adler2-2.0.1
                                rust-aho-corasick-1.1.5
                                rust-anyhow-1.0.105
                                rust-asn1-rs-0.7.2
                                rust-asn1-rs-derive-0.6.0
                                rust-asn1-rs-impl-0.2.0
                                rust-async-channel-2.5.0
                                rust-atk-0.19.0
                                rust-atk-sys-0.19.0
                                rust-atomic-waker-1.1.2
                                rust-autocfg-1.5.2
                                rust-base64-0.21.7
                                rust-base64-0.22.1
                                rust-base64-0.23.1
                                rust-bit-set-0.11.1
                                rust-bit-vec-0.10.2
                                rust-bit-vec-0.9.1
                                rust-bitflags-2.13.2
                                rust-block-buffer-0.10.4
                                rust-block-buffer-0.12.2
                                rust-block2-0.6.2
                                rust-bumpalo-3.20.4
                                rust-byteorder-1.5.1
                                rust-bytes-1.12.2
                                rust-cairo-rs-0.22.11
                                rust-cairo-sys-rs-0.22.9
                                rust-camino-1.2.6
                                rust-cargo-metadata-0.23.1
                                rust-cargo-platform-0.3.3
                                rust-cargo-toml-1.0.1
                                rust-cc-1.14.0
                                rust-cesu8-1.1.0
                                rust-cfb-0.14.0
                                rust-cfg-expr-0.20.11
                                rust-cfg-if-1.0.5
                                rust-combine-4.6.10
                                rust-concurrent-queue-2.5.0
                                rust-const-oid-0.10.3
                                rust-cookie-0.18.4
                                rust-core-foundation-0.10.1
                                rust-core-foundation-sys-0.8.7
                                rust-core-graphics-0.25.0
                                rust-core-graphics-types-0.2.0
                                rust-cpufeatures-0.2.17
                                rust-cpufeatures-0.3.2
                                rust-crc32fast-1.5.6
                                rust-crossbeam-channel-0.5.17
                                rust-crossbeam-utils-0.8.23
                                rust-crypto-common-0.1.7
                                rust-crypto-common-0.2.2
                                rust-cssparser-0.38.0
                                rust-cssparser-macros-0.7.1
                                rust-ctor-1.0.15
                                rust-darling-0.24.1
                                rust-darling-core-0.24.1
                                rust-darling-macro-0.24.1
                                rust-data-encoding-2.11.1
                                rust-der-parser-10.0.0
                                rust-deranged-0.5.9
                                rust-derive-more-2.1.1
                                rust-derive-more-impl-2.1.1
                                rust-digest-0.10.7
                                rust-digest-0.11.3
                                rust-dirs-7.0.0
                                rust-dirs-sys-0.5.0
                                rust-dispatch2-0.3.1
                                rust-displaydoc-0.2.7
                                rust-dlopen2-0.8.2
                                rust-dlopen2-derive-0.4.3
                                rust-dom-query-0.30.0
                                rust-dpi-0.1.2
                                rust-dtoa-1.0.11
                                rust-dtoa-short-0.3.5
                                rust-dunce-1.0.5
                                rust-dyn-clone-1.0.20
                                rust-embed-plist-1.2.2
                                rust-embed-resource-3.0.12
                                rust-equivalent-1.0.3
                                rust-erased-serde-0.4.12
                                rust-errno-0.3.15
                                rust-event-listener-5.4.2
                                rust-event-listener-strategy-0.5.4
                                rust-fastrand-2.5.0
                                rust-fdeflate-0.3.7
                                rust-field-offset-0.3.7
                                rust-find-msvc-tools-0.1.18
                                rust-flate2-1.1.11
                                rust-fnv-1.0.7
                                rust-foldhash-0.2.0
                                rust-foreign-types-0.5.0
                                rust-foreign-types-macros-0.2.4
                                rust-foreign-types-shared-0.3.1
                                rust-form-urlencoded-1.2.3
                                rust-futures-channel-0.3.34
                                rust-futures-core-0.3.34
                                rust-futures-executor-0.3.34
                                rust-futures-io-0.3.34
                                rust-futures-macro-0.3.34
                                rust-futures-sink-0.3.34
                                rust-futures-task-0.3.34
                                rust-futures-util-0.3.34
                                rust-gdk-0.19.0
                                rust-gdk-pixbuf-0.22.11
                                rust-gdk-pixbuf-sys-0.22.9
                                rust-gdk-sys-0.19.0
                                rust-gdkwayland-sys-0.19.0
                                rust-generic-array-0.14.7
                                rust-getrandom-0.2.17
                                rust-getrandom-0.3.4
                                rust-getrandom-0.4.4
                                rust-gio-0.22.11
                                rust-gio-sys-0.22.11
                                rust-glib-0.22.11
                                rust-glib-macros-0.22.11
                                rust-glib-sys-0.22.11
                                rust-glob-0.3.4
                                rust-gobject-sys-0.22.9
                                rust-gtk-0.19.0
                                rust-gtk-sys-0.19.0
                                rust-gtk3-macros-0.19.0
                                rust-hashbrown-0.17.2
                                rust-heck-0.5.0
                                rust-html5ever-0.40.1
                                rust-http-1.6.0
                                rust-http-body-1.1.0
                                rust-http-body-util-0.1.5
                                rust-httparse-1.10.1
                                rust-httpdate-1.0.4
                                rust-hybrid-array-0.4.16
                                rust-hyper-1.13.1
                                rust-hyper-util-0.1.22
                                rust-ico-0.6.0
                                rust-icu-collections-2.4.0
                                rust-icu-locale-core-2.4.0
                                rust-icu-normalizer-2.4.0
                                rust-icu-normalizer-data-2.4.0
                                rust-icu-properties-2.4.0
                                rust-icu-properties-data-2.4.0
                                rust-icu-provider-2.4.0
                                rust-ident-case-1.0.1
                                rust-idna-1.1.0
                                rust-idna-adapter-1.2.2
                                rust-indexmap-2.15.0
                                rust-infer-0.22.0
                                rust-ipnet-2.12.3
                                rust-itoa-1.0.19
                                rust-javascriptcore-rs-2.1.0
                                rust-javascriptcore-rs-sys-2.1.0
                                rust-jni-0.21.1
                                rust-jni-sys-0.3.1
                                rust-jni-sys-0.4.1
                                rust-jni-sys-macros-0.4.1
                                rust-js-sys-0.3.107
                                rust-json-patch-5.0.0
                                rust-jsonptr-0.8.2
                                rust-keyboard-types-0.8.3
                                rust-lazy-static-1.5.1
                                rust-libc-0.2.191
                                rust-libredox-0.1.25
                                rust-link-section-0.19.5
                                rust-litemap-0.8.3
                                rust-lock-api-0.4.14
                                rust-log-0.4.35
                                rust-markup5ever-0.40.0
                                rust-memchr-2.8.4
                                rust-memoffset-0.9.1
                                rust-mime-0.3.18
                                rust-minimal-lexical-0.2.1
                                rust-miniz-oxide-0.8.9
                                rust-miniz-oxide-0.9.1
                                rust-mio-1.2.6
                                rust-muda-0.22.3
                                rust-ndk-0.9.0
                                rust-ndk-context-0.1.1
                                rust-ndk-sys-0.6.0+11769913
                                rust-new-debug-unreachable-1.0.6
                                rust-nom-7.1.3
                                rust-num-bigint-0.4.8
                                rust-num-conv-0.2.2
                                rust-num-enum-0.7.6
                                rust-num-enum-derive-0.7.6
                                rust-num-integer-0.1.47
                                rust-num-traits-0.2.19
                                rust-objc2-0.6.5
                                rust-objc2-app-kit-0.3.2
                                rust-objc2-cloud-kit-0.3.2
                                rust-objc2-core-data-0.3.2
                                rust-objc2-core-foundation-0.3.2
                                rust-objc2-core-graphics-0.3.2
                                rust-objc2-core-image-0.3.2
                                rust-objc2-core-location-0.3.2
                                rust-objc2-core-text-0.3.2
                                rust-objc2-encode-4.1.0
                                rust-objc2-exception-helper-0.1.1
                                rust-objc2-foundation-0.3.2
                                rust-objc2-io-surface-0.3.2
                                rust-objc2-quartz-core-0.3.2
                                rust-objc2-ui-kit-0.3.2
                                rust-objc2-user-notifications-0.3.2
                                rust-objc2-web-kit-0.3.2
                                rust-oid-registry-0.8.1
                                rust-once-cell-1.21.4
                                rust-option-ext-0.2.0
                                rust-pango-0.22.9
                                rust-pango-sys-0.22.11
                                rust-parking-2.2.1
                                rust-parking-lot-0.12.5
                                rust-parking-lot-core-0.9.12
                                rust-pem-4.0.1
                                rust-percent-encoding-2.3.2
                                rust-phf-0.14.0
                                rust-phf-codegen-0.14.0
                                rust-phf-generator-0.14.0
                                rust-phf-macros-0.14.0
                                rust-phf-shared-0.14.0
                                rust-pin-project-lite-0.2.19
                                rust-pkg-config-0.3.34
                                rust-plist-1.10.5
                                rust-png-0.18.1
                                rust-potential-utf-0.1.6
                                rust-powerfmt-0.2.1
                                rust-precomputed-hash-0.1.1
                                rust-proc-macro-crate-3.5.0
                                rust-proc-macro2-1.0.107
                                rust-quick-xml-0.42.0
                                rust-quote-1.0.47
                                rust-r-efi-5.3.0
                                rust-r-efi-7.2.0
                                rust-raw-window-handle-0.6.2
                                rust-rcgen-0.14.12
                                rust-redox-syscall-0.5.18
                                rust-redox-users-0.5.3
                                rust-regex-1.13.2
                                rust-regex-automata-0.4.19
                                rust-regex-syntax-0.8.12
                                rust-reqwest-0.13.5
                                rust-ring-0.17.14
                                rust-rustc-hash-2.1.5
                                rust-rustc-version-0.4.1
                                rust-rusticata-macros-4.1.0
                                rust-rustls-0.23.49
                                rust-rustls-pki-types-1.16.0
                                rust-rustls-webpki-0.103.17
                                rust-rustversion-1.0.23
                                rust-same-file-1.0.6
                                rust-schemars-0.8.22
                                rust-schemars-derive-0.8.22
                                rust-scopeguard-1.2.0
                                rust-selectors-0.41.0
                                rust-semver-1.0.28
                                rust-serde-1.0.230
                                rust-serde-core-1.0.230
                                rust-serde-derive-1.0.230
                                rust-serde-derive-internals-0.29.1
                                rust-serde-json-1.0.157
                                rust-serde-repr-0.1.21
                                rust-serde-spanned-1.1.3
                                rust-serde-untagged-0.1.9
                                rust-serde-with-3.25.0
                                rust-serde-with-macros-3.25.0
                                rust-serialize-to-javascript-0.1.2
                                rust-serialize-to-javascript-impl-0.1.2
                                rust-servo-arc-0.5.0
                                rust-sha2-0.10.9
                                rust-sha2-0.11.3
                                rust-shlex-2.0.1
                                rust-signal-hook-registry-1.4.9
                                rust-simd-adler32-0.3.10
                                rust-siphasher-1.0.5
                                rust-slab-0.4.12
                                rust-smallvec-1.16.6
                                rust-socket2-0.6.7
                                rust-soup3-0.9.0
                                rust-soup3-sys-0.9.0
                                rust-stable-deref-trait-1.2.1
                                rust-static-vcruntime-3.0.0
                                rust-string-cache-0.11.0
                                rust-string-cache-codegen-0.11.2
                                rust-strsim-0.11.1
                                rust-subtle-2.6.1
                                rust-swift-rs-1.0.9
                                rust-syn-2.0.119
                                rust-syn-3.0.10
                                rust-sync-wrapper-1.0.3
                                rust-synstructure-0.13.2
                                rust-synstructure-0.14.0
                                rust-system-deps-7.0.8
                                rust-system-deps-9.0.1
                                rust-tao-0.38.0
                                rust-tao-macros-0.1.4
                                rust-target-lexicon-0.13.5
                                rust-tauri-2.13.1
                                rust-tauri-build-2.8.1
                                rust-tauri-codegen-2.8.1
                                rust-tauri-macros-2.8.1
                                rust-tauri-runtime-2.13.1
                                rust-tauri-runtime-wry-2.14.0
                                rust-tauri-utils-2.11.1
                                rust-tauri-winres-0.3.7
                                rust-tendril-0.5.1
                                rust-thiserror-1.0.69
                                rust-thiserror-2.0.21
                                rust-thiserror-impl-1.0.69
                                rust-thiserror-impl-2.0.21
                                rust-time-0.3.55
                                rust-time-core-0.1.9
                                rust-time-macros-0.2.32
                                rust-tinystr-0.8.5
                                rust-tokio-1.54.2
                                rust-tokio-macros-2.7.2
                                rust-tokio-rustls-0.26.6
                                rust-tokio-util-0.7.20
                                rust-toml-1.2.3+spec-1.1.0
                                rust-toml-datetime-1.1.3+spec-1.1.0
                                rust-toml-edit-0.25.22+spec-1.1.0
                                rust-toml-parser-1.1.7+spec-1.1.0
                                rust-toml-writer-1.2.0+spec-1.1.0
                                rust-tower-0.5.3
                                rust-tower-http-0.6.11
                                rust-tower-layer-0.3.3
                                rust-tower-service-0.3.3
                                rust-tracing-0.1.45
                                rust-tracing-core-0.1.37
                                rust-try-lock-0.2.5
                                rust-typeid-1.0.3
                                rust-typenum-1.20.1
                                rust-unicode-ident-1.0.27
                                rust-unicode-segmentation-1.14.0
                                rust-untrusted-0.9.0
                                rust-url-2.5.9
                                rust-urlpattern-0.6.0
                                rust-utf-types-1.0.0
                                rust-utf8-iter-1.1.0
                                rust-uuid-1.29.3
                                rust-version-check-0.9.5
                                rust-version-compare-0.2.2
                                rust-vswhom-0.1.0
                                rust-vswhom-sys-0.1.3
                                rust-walkdir-2.5.1
                                rust-want-0.3.2
                                rust-wasi-0.11.1+wasi-snapshot-preview1
                                rust-wasip2-1.0.4+wasi-0.2.12
                                rust-wasm-bindgen-0.2.130
                                rust-wasm-bindgen-futures-0.4.80
                                rust-wasm-bindgen-macro-0.2.130
                                rust-wasm-bindgen-macro-support-0.2.130
                                rust-wasm-bindgen-shared-0.2.130
                                rust-wasm-streams-0.5.0
                                rust-web-atoms-0.3.0
                                rust-web-sys-0.3.107
                                rust-web-time-1.1.0
                                rust-webkit2gtk-3.1.0
                                rust-webkit2gtk-sys-3.1.0
                                rust-webpki-roots-1.0.12
                                rust-webview2-com-0.39.1
                                rust-webview2-com-macros-0.8.1
                                rust-webview2-com-sys-0.39.1
                                rust-winapi-0.3.9
                                rust-winapi-i686-pc-windows-gnu-0.4.0
                                rust-winapi-util-0.1.11
                                rust-winapi-x86-64-pc-windows-gnu-0.4.0
                                rust-window-vibrancy-0.8.1
                                rust-windows-0.62.2
                                rust-windows-aarch64-gnullvm-0.42.2
                                rust-windows-aarch64-gnullvm-0.52.6
                                rust-windows-aarch64-msvc-0.42.2
                                rust-windows-aarch64-msvc-0.52.6
                                rust-windows-collections-0.3.2
                                rust-windows-core-0.62.2
                                rust-windows-future-0.3.2
                                rust-windows-i686-gnu-0.42.2
                                rust-windows-i686-gnu-0.52.6
                                rust-windows-i686-gnullvm-0.52.6
                                rust-windows-i686-msvc-0.42.2
                                rust-windows-i686-msvc-0.52.6
                                rust-windows-implement-0.60.2
                                rust-windows-interface-0.59.3
                                rust-windows-link-0.2.1
                                rust-windows-numerics-0.3.1
                                rust-windows-result-0.4.1
                                rust-windows-strings-0.5.1
                                rust-windows-sys-0.45.0
                                rust-windows-sys-0.52.0
                                rust-windows-sys-0.61.2
                                rust-windows-targets-0.42.2
                                rust-windows-targets-0.52.6
                                rust-windows-threading-0.2.1
                                rust-windows-version-0.1.7
                                rust-windows-x86-64-gnu-0.42.2
                                rust-windows-x86-64-gnu-0.52.6
                                rust-windows-x86-64-gnullvm-0.42.2
                                rust-windows-x86-64-gnullvm-0.52.6
                                rust-windows-x86-64-msvc-0.42.2
                                rust-windows-x86-64-msvc-0.52.6
                                rust-winnow-1.0.5
                                rust-winreg-0.56.0
                                rust-wit-bindgen-0.57.1
                                rust-writeable-0.6.4
                                rust-wry-0.58.2
                                rust-x509-parser-0.18.1
                                rust-yasna-0.6.0
                                rust-yoke-0.8.4
                                rust-yoke-derive-0.8.4
                                rust-zerofrom-0.1.8
                                rust-zerofrom-derive-0.1.8
                                rust-zeroize-1.9.2
                                rust-zerotrie-0.2.5
                                rust-zerovec-0.11.9
                                rust-zerovec-derive-0.11.7
                                rust-zlib-rs-0.6.10
                                rust-zmij-1.0.23)))
