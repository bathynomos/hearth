# Machines with a 64-bit ARM processor

Written by `cargo xtask machines` from the kernel of the image ([ADR 0059](adr/0059-arm-machines-from-device-trees.md)). The numbers count device trees: a machine may have several, one for each version of its board.

513 machines have storage, a USB port, a screen or an output for one, and a GPU with OpenGL ES 3. The image has the drivers of all four for 313 of them. **None is known to work until someone tries it**, and each needs firmware that starts UEFI programs from a USB drive, its own or one that BathynomOS provides. The Anbernic handhelds with an Allwinner H700 are not here: they have an image of their own, with another kernel, and none has been tried either ([ADR 0069](adr/0069-a-family-with-a-kernel-of-its-own.md), [first try](first-try-h700.md)). Neither is the Nintendo Switch, for the same reason.

## Expected to start

| Processor | Machines |
|---|---|
| `allwinner,sun50i-h6` | Beelink GS1; OrangePi 3; OrangePi Lite2; OrangePi One Plus; Pine64 PINE H64 Model A; Pine64 PINE H64 Model B; TaiqiCat (TQC) A01; Tanix TX6; Tanix TX6 mini |
| `amlogic,g12a` | Amlogic Meson G12A U200 Development Board; Freebox Player Pop; Radxa Zero; SEI Robotics SEI510; Shenzhen Amediatech Technology Co., Ltd X96 Max |
| `amlogic,g12b` | BananaPi BPI-CM4IO Baseboard with BPI-CM4 Module; BananaPi M2S; Beelink GS-King X; Beelink GT-King; Beelink GT-King Pro; Dreambox One; Dreambox Two; Hardkernel ODROID-N2; Hardkernel ODROID-N2L; Hardkernel ODROID-N2Plus; Khadas VIM3; Libre Computer AML-A311D-CC Alta; MNT Reform 2 with BPI-CM4 Module; Radxa Zero2; Ugoos AM6 |
| `amlogic,meson-gxm` | Amlogic Meson GXM (S912) Q200 Development Board; Amlogic Meson GXM (S912) Q201 Development Board; Beelink GT1 Ultimate; Khadas VIM2; Libre Computer AML-S912-PC; MeCool KIII Pro; Minix Neo U9-H; NEXBOX A1; Tanix TX9 Pro; Tronsmart Vega S96; Ugoos AM3; WeTek Core 2 |
| `amlogic,sm1` | Banana Pi BPI-M2-PRO; Banana Pi BPI-M5; Hardkernel ODROID-C4; Hardkernel ODROID-HC4; Khadas VIM3L; Libre Computer AML-S905D3-CC Solitude; SEI Robotics SEI610; Shenzhen Amediatech Technology Co., Ltd X96 Air; Shenzhen CYX Industrial Co., Ltd A95XF3-AIR; Shenzhen Haochuangyi Technology Co., Ltd H96 Max |
| `brcm,bcm2711` | Raspberry Pi 4 Model B; Raspberry Pi 400; Raspberry Pi Compute Module 4 IO Board |
| `mediatek,mt8183` | Google burnet board; Google cozmo board; Google damu board; Google fennel sku1 board; Google fennel sku6 board; Google fennel sku7 board; Google fennel14 sku0 board; Google fennel14 sku2 board; Google juniper sku16 board; Google kappa board; Google katsu board; Google katsu sku38 board; Google kenzo sku17 board; Google makomo sku0 board; Google makomo sku1 board; Google pico board; Google pico6 board; Google willow board sku0; Google willow board sku1; MediaTek kakadu board; MediaTek kakadu board sku22; MediaTek kodama sku16 board; MediaTek kodama sku272 board; MediaTek kodama sku288 board; MediaTek kodama sku32 board; MediaTek krane sku0 board; MediaTek krane sku176 board |
| `mediatek,mt8186` | Google Magneton board; Google Ponyta sku0 board; Google Ponyta sku1 board; Google Rusty board; Google Steelix board; Google Tentacool board; Google Tentacruel board; Google Voltorb board; Google chinchou CZ1104CM2A/CZ1204CM2A; Google chinchou CZ1104FM2A/CZ1204FM2A; Google chinchou CZ1104FM2A/CZ1204FM2A/CZ1104CM2A/CZ1204CM2A; Google squirtle board |
| `qcom,apq8016` | Qualcomm Technologies, Inc. APQ 8016 SBC |
| `qcom,apq8096` | Qualcomm Technologies, Inc. DB820c |
| `qcom,msm8916` | Samsung Galaxy Tab A 8.0 (2015); Samsung Galaxy Tab A 9.7 (2015) |
| `qcom,qcm2290` | Qualcomm Technologies, Inc. Robotics RB1 |
| `qcom,sc7180` | Google CoachZ (rev1 - 2); Google CoachZ (rev1 - 2) with LTE; Google CoachZ (rev3+); Google CoachZ (rev3+) with LTE; Google Homestar (rev2); Google Homestar (rev3); Google Homestar (rev4+); Google Kingoftown; Google Lazor (rev1 - 2); Google Lazor (rev1 - 2) with KB Backlight; Google Lazor (rev1 - 2) with LTE; Google Lazor (rev10+); Google Lazor (rev10+) with KB Backlight; Google Lazor (rev10+) with LTE; Google Lazor (rev3 - 8); Google Lazor (rev3 - 8) with KB Backlight; Google Lazor (rev3 - 8) with LTE; Google Lazor (rev9); Google Lazor (rev9) with KB Backlight; Google Lazor (rev9) with LTE; Google Lazor Limozeen (rev10+); Google Lazor Limozeen (rev4 - rev8); Google Lazor Limozeen (rev9); Google Lazor Limozeen without Touchscreen (rev10+); Google Lazor Limozeen without Touchscreen (rev4); Google Lazor Limozeen without Touchscreen (rev5 - rev8); Google Lazor Limozeen without Touchscreen (rev9); Google Pazquel (Parade); Google Pazquel (Parade,LTE); Google Pazquel (Parade,WIFI-only); Google Pazquel (TI); Google Pazquel (TI,LTE); Google Pompom (rev1); Google Pompom (rev1) with LTE; Google Pompom (rev2); Google Pompom (rev2) with LTE; Google Pompom (rev3+); Google Pompom (rev3+) with LTE; Google Quackingstick (rev0+); Google Quackingstick (rev0+) with LTE; Google Trogdor (rev1+); Google Trogdor (rev1+) with LTE; Google Wormdingler rev1+ (BOE, rt5682s); Google Wormdingler rev1+ (INX, rt5682s); Google Wormdingler rev1+ BOE panel board; Google Wormdingler rev1+ INX panel board; Qualcomm Technologies, Inc. SC7180 IDP |
| `qcom,sc8280xp` | Lenovo ThinkPad X13s |
| `qcom,sdm845` | Qualcomm Technologies, Inc. SDM845 MTP; SHIFT SHIFT6mq; Thundercomm Dragonboard 845c |
| `qcom,x1e80100` | Dell XPS 13 9345; Lenovo ThinkPad T14s Gen 6 (LCD); Lenovo ThinkPad T14s Gen 6 (OLED); Lenovo Yoga Slim 7x; Qualcomm Technologies, Inc. Hamoa IoT EVK; Qualcomm Technologies, Inc. X1E001DE Snapdragon Devkit for Windows; Qualcomm Technologies, Inc. X1E80100 CRD; Qualcomm Technologies, Inc. X1E80100 QCP |
| `qcom,x1p42100` | Qualcomm Technologies, Inc. Purwa IoT EVK; Qualcomm Technologies, Inc. X1P42100 CRD |
| `rockchip,rk3326` | GameForce Chi |
| `rockchip,rk3399` | 96boards RK3399 Ficus; 96boards Rock960; Excavator-RK3399 Board; Firefly ROC-RK3399-PC Board; Firefly ROC-RK3399-PC Mezzanine Board; Firefly ROC-RK3399-PC-PLUS Board; Firefly-RK3399 Board; FriendlyARM NanoPi NEO4; FriendlyElec NanoPC-T4; FriendlyElec NanoPi M4; FriendlyElec NanoPi M4B; Google Bob; Google Kevin; Google Scarlet; Hugsun X99 TV BOX; Khadas Edge; Khadas Edge-Captain; Khadas Edge-V; Leez RK3399 P710; OPEN AI LAB EAIDK-610; Orange Pi RK3399 Board; Pine64 Pinebook Pro; Pine64 RockPro64 v2.0; Pine64 RockPro64 v2.1; Radxa ROCK 4C+; Radxa ROCK 4SE; Radxa ROCK Pi 4A; Radxa ROCK Pi 4A+; Radxa ROCK Pi 4B; Radxa ROCK Pi 4B+; Radxa ROCK Pi 4C; Rockchip RK3399 EVB IND LPDDR4 Board; Sapphire-RK3399 Board; Theobroma Systems RK3399-Q7 SoM |
| `rockchip,rk3566` | Anbernic RG353PS; BigTreeTech CB2; BigTreeTech Pi 2; EmbedFire LubanCat 1; Firefly Station M2; Hardkernel ODROID-M1S; LCKFB Taishan Pi RK3566; Pine64 Quartz64 Model A; Pine64 Quartz64 Model B; Pine64 SOQuartz on Blade carrier board; Pine64 SOQuartz on CM4-IO carrier board; Pine64 SOQuartz on Model A carrier board; Powkiddy RGB10MAX3; Powkiddy RGB20SX; Powkiddy RGB30; Radxa Compute Module 3(CM3) IO Board; Radxa ROCK 3C; Radxa ZERO 3E; Radxa ZERO 3W; Rockchip RK3566 BOX DEMO Board; Xunlong Orange Pi 3B v1.1; Xunlong Orange Pi 3B v2.1 |
| `rockchip,rk3568` | 9Tripod X3568 v4; Ariaboard Photonicat; Bananapi-R2 Pro (RK3568) DDR4 Board; EmbedFire LubanCat 2; Firefly Station P2; FriendlyElec NanoPi R5C; FriendlyElec NanoPi R5S; Graperain G3568 v2; HINLINK H66K; HINLINK H68K; Hardkernel ODROID-M1; LincPlus LincStation E1; LinkEase EasePi R1; Radxa CM3J on RPi CM4 IO Board; Radxa ROCK 3A; Radxa ROCK 3B; WolfVision PF5 |
| `rockchip,rk3576` | 100ASK DshanPi A1 board; ArmSoM CM5-IO; ArmSoM Sige5; FriendlyElec NanoPi M5; FriendlyElec NanoPi R76S; Khadas Edge-2L; Luckfox Omni3576 Carrier Board; Radxa ROCK 4D; Rockchip RK3576 EVB V10 Board; Rockchip RK3576 EVB2 V10 Board |
| `rockchip,rk3588` | ArmSoM Sige7; ArmSoM W3; CoolPi CM5 GenBook; EmbedFire LubanCat 5IO; Firefly ITX-3588J; Firefly ROC-RK3588-RT; FriendlyElec CM3588 NAS; FriendlyElec NanoPC-T6; FriendlyElec NanoPC-T6 LTS; H96 Max V58 TV Box; MNT Reform 2 with RCORE RK3588 Module; RK3588 CoolPi CM5 EVB; Radxa ROCK 5 ITX; Radxa ROCK 5B; Radxa ROCK 5B+; Radxa ROCK 5T; Rockchip RK3588 EVB1 V10 Board; Rockchip RK3588 EVB2 V10 Board; Theobroma Systems RK3588-Q7 SoM on Haikou devkit; Theobroma Systems RK3588-SBC Jaguar; Vicharak Axon; Xunlong Orange Pi 5 Max; Xunlong Orange Pi 5 Plus; Xunlong Orange Pi 5 Ultra; Youyeetoo YY3588 |
| `rockchip,rk3588s` | EmbedFire LubanCat-4; Firefly Station M3; FriendlyElec NanoPi M6; FriendlyElec NanoPi R6C; FriendlyElec NanoPi R6S; Hardkernel ODROID-M2; Indiedroid Nova; Khadas Edge2; RK3588S CoolPi 4 Model B; Radxa Compute Module 5 (CM5) IO Board; Radxa ROCK 5A; Radxa ROCK 5C; Xunlong Orange Pi 5; Xunlong Orange Pi 5 Pro; Xunlong Orange Pi 5B; Xunlong Orange Pi CM5 Base |

## Recognized by their firmware

Their own firmware starts BathynomOS but gives no device tree: the kernel image holds it, and systemd chooses it ([ADR 0096](adr/0096-arm-laptops-with-uefi.md)).

Dell XPS 13 9345; Lenovo ThinkPad T14s Gen 6 (LCD); Lenovo ThinkPad T14s Gen 6 (OLED); Lenovo ThinkPad X13s; Lenovo Yoga Slim 7x; Qualcomm Technologies, Inc. X1E001DE Snapdragon Devkit for Windows; Qualcomm Technologies, Inc. X1E80100 CRD.

## With a boot loader of BathynomOS

Of those, the single-board computers for which `image/arm64/single-board` has a boot loader to build ([ADR 0095](adr/0095-boot-loaders-of-single-board-computers.md), which says which ones were), and the name of the file.

| Machine | File |
|---|---|
| 9Tripod X3568 v4 | `9tripod,x3568-v4.img` |
| ArmSoM Sige5 | `armsom,sige5.img` |
| ArmSoM Sige7 | `armsom,sige7.img` |
| Beelink GS1 | `azw,beelink-gs1.img` |
| RK3588S CoolPi 4 Model B | `coolpi,pi-4b.img` |
| RK3588 CoolPi CM5 EVB | `coolpi,pi-cm5-evb.img` |
| CoolPi CM5 GenBook | `coolpi,pi-cm5-genbook.img` |
| EmbedFire LubanCat 2 | `embedfire,lubancat-2.img` |
| Firefly-RK3399 Board | `firefly,firefly-rk3399.img` |
| Firefly Station M3 | `firefly,rk3588s-roc-pc.img` |
| Firefly ROC-RK3399-PC Board | `firefly,roc-rk3399-pc.img` |
| Firefly ROC-RK3399-PC Mezzanine Board | `firefly,roc-rk3399-pc-mezzanine.img` |
| Firefly ROC-RK3399-PC-PLUS Board | `firefly,roc-rk3399-pc-plus.img` |
| FriendlyElec CM3588 NAS | `friendlyarm,cm3588-nas.img` |
| FriendlyElec NanoPC-T4 | `friendlyarm,nanopc-t4.img` |
| FriendlyElec NanoPC-T6 | `friendlyarm,nanopc-t6.img` |
| FriendlyElec NanoPC-T6 LTS | `friendlyarm,nanopc-t6-lts.img` |
| FriendlyElec NanoPi M4 | `friendlyarm,nanopi-m4.img` |
| FriendlyElec NanoPi M4B | `friendlyarm,nanopi-m4b.img` |
| FriendlyElec NanoPi M5 | `friendlyarm,nanopi-m5.img` |
| FriendlyARM NanoPi NEO4 | `friendlyarm,nanopi-neo4.img` |
| FriendlyElec NanoPi R5C | `friendlyarm,nanopi-r5c.img` |
| FriendlyElec NanoPi R5S | `friendlyarm,nanopi-r5s.img` |
| FriendlyElec NanoPi R6C | `friendlyarm,nanopi-r6c.img` |
| FriendlyElec NanoPi R6S | `friendlyarm,nanopi-r6s.img` |
| FriendlyElec NanoPi R76S | `friendlyarm,nanopi-r76s.img` |
| Graperain G3568 v2 | `graperain,g3568-v2.img` |
| Hardkernel ODROID-M1 | `hardkernel,odroid-m1.img` |
| Hardkernel ODROID-M1S | `hardkernel,odroid-m1s.img` |
| Hardkernel ODROID-M2 | `hardkernel,odroid-m2.img` |
| Indiedroid Nova | `indiedroid,nova.img` |
| Khadas Edge | `khadas,edge.img` |
| Khadas Edge-Captain | `khadas,edge-captain.img` |
| Khadas Edge-V | `khadas,edge-v.img` |
| Khadas Edge2 | `khadas,edge2.img` |
| LCKFB Taishan Pi RK3566 | `lckfb,tspi-rk3566.img` |
| Leez RK3399 P710 | `leez,p710.img` |
| LinkEase EasePi R1 | `linkease,easepi-r1.img` |
| Luckfox Omni3576 Carrier Board | `luckfox,omni3576.img` |
| MNT Reform 2 with RCORE RK3588 Module | `mntre,reform2-rcore.img` |
| OPEN AI LAB EAIDK-610 | `openailab,eaidk-610.img` |
| Tanix TX6 | `oranth,tanix-tx6.img` |
| Pine64 PINE H64 Model A | `pine64,pine-h64.img` |
| Pine64 Pinebook Pro | `pine64,pinebook-pro.img` |
| Pine64 Quartz64 Model A | `pine64,quartz64-a.img` |
| Pine64 Quartz64 Model B | `pine64,quartz64-b.img` |
| Pine64 RockPro64 v2.1 | `pine64,rockpro64-v2.1.img` |
| Pine64 SOQuartz on Blade carrier board | `pine64,soquartz-blade.img` |
| Pine64 SOQuartz on CM4-IO carrier board | `pine64,soquartz-cm4io.img` |
| Pine64 SOQuartz on Model A carrier board | `pine64,soquartz-model-a.img` |
| Radxa Compute Module 3(CM3) IO Board | `radxa,cm3-io.img` |
| Radxa ROCK 3B | `radxa,rock-3b.img` |
| Radxa ROCK 3C | `radxa,rock-3c.img` |
| Radxa ROCK 4C+ | `radxa,rock-4c-plus.img` |
| Radxa ROCK 4D | `radxa,rock-4d.img` |
| Radxa ROCK 4SE | `radxa,rock-4se.img` |
| Radxa ROCK 5 ITX | `radxa,rock-5-itx.img` |
| Radxa ROCK 5A | `radxa,rock-5a.img` |
| Radxa ROCK 5B | `radxa,rock-5b.img` |
| Radxa ROCK 5B+ | `radxa,rock-5b-plus.img` |
| Radxa ROCK 5C | `radxa,rock-5c.img` |
| Radxa ROCK 5T | `radxa,rock-5t.img` |
| Radxa ROCK 3A | `radxa,rock3a.img` |
| Radxa ROCK Pi 4A | `radxa,rockpi4a.img` |
| Radxa ROCK Pi 4C | `radxa,rockpi4c.img` |
| Radxa ZERO 3E | `radxa,zero-3e.img` |
| Radxa ZERO 3W | `radxa,zero-3w.img` |
| Rockchip RK3588 EVB1 V10 Board | `rockchip,rk3588-evb1-v10.img` |
| Bananapi-R2 Pro (RK3568) DDR4 Board | `sinovoip,rk3568-bpi-r2pro.img` |
| Theobroma Systems RK3399-Q7 SoM | `tsd,rk3399-puma-haikou.img` |
| Theobroma Systems RK3588-SBC Jaguar | `tsd,rk3588-jaguar.img` |
| Theobroma Systems RK3588-Q7 SoM on Haikou devkit | `tsd,rk3588-tiger-haikou.img` |
| 96boards RK3399 Ficus | `vamrs,ficus.img` |
| 96boards Rock960 | `vamrs,rock960.img` |
| OrangePi 3 | `xunlong,orangepi-3.img` |
| Xunlong Orange Pi 3B v1.1 | `xunlong,orangepi-3b-v1.1.img` |
| Xunlong Orange Pi 3B v2.1 | `xunlong,orangepi-3b-v2.1.img` |
| Xunlong Orange Pi 5 | `xunlong,orangepi-5.img` |
| Xunlong Orange Pi 5 Max | `xunlong,orangepi-5-max.img` |
| Xunlong Orange Pi 5 Plus | `xunlong,orangepi-5-plus.img` |
| Xunlong Orange Pi 5 Pro | `xunlong,orangepi-5-pro.img` |
| Xunlong Orange Pi 5 Ultra | `xunlong,orangepi-5-ultra.img` |
| OrangePi Lite2 | `xunlong,orangepi-lite2.img` |
| OrangePi One Plus | `xunlong,orangepi-one-plus.img` |
| Orange Pi RK3399 Board | `xunlong,rk3399-orangepi.img` |

## One step away

Machines that lack a single driver, or a single file of firmware for their GPU.

| Device or file | Machines |
|---|---|
| `leadtek,ltk050h3148w` | 5 |
| `mediatek,mt8173-gpu` | 4 |
| `qcom/x1e80100/microsoft/qcdxkmsuc8380.mbn` | 4 |
| `anbernic,rg353p-panel` | 3 |
| `elida,kd35t133` | 3 |
| `anbernic,rg-arc-panel` | 2 |
| `boe,th101mb31ig002-28a` | 2 |
| `brcm,bcm2712-iommu` | 2 |
| `feiyang,fy07024di26a30d` | 2 |
| `khadas,ts050` | 2 |
| `leadtek,ltk050h3146w-a2` | 2 |
| `qcom/x1p42100/ASUSTeK/zenbook-a14/qcdxkmsucpurwa.mbn` | 2 |
| `admatec,9904379` | 1 |
| `anbernic,panel-vita-pro` | 1 |
| `anbernic,rg351v-panel` | 1 |
| `elida,kd50t048a` | 1 |
| `huiling,hl055fhav028c` | 1 |
| `leadtek,ltk050h3146w` | 1 |
| `leadtek,ltk500hd1829` | 1 |
| `nvidia,tegra124-pwm` | 1 |
| `powkiddy,rk2023-panel` | 1 |
| `powkiddy,x55-panel` | 1 |
| `qcom/sc7180/acer/aspire1/qcdxkmsuc7180.mbn` | 1 |
| `qcom/sc7180/ecs/liva-qc710/qcdxkmsuc7180.mbn` | 1 |
| `qcom/sc8180x/LENOVO/82AK/qcdxkmsuc8180.mbn` | 1 |
| `qcom/sc8180x/qcdxkmsuc8180.mbn` | 1 |
| `qcom/sc8280xp/HUAWEI/gaokun3/qcdxkmsuc8280.mbn` | 1 |
| `qcom/sc8280xp/MICROSOFT/SurfacePro9/qcdxkmsuc8280.mbn` | 1 |
| `qcom/sc8280xp/microsoft/blackrock/qcdxkmsuc8280.mbn` | 1 |
| `qcom/sc8280xp/qcdxkmsuc8280.mbn` | 1 |
| `qcom/sdm850/HUAWEI/AL09/qcdxkmsuc850.mbn` | 1 |
| `qcom/sdm850/LENOVO/81JL/qcdxkmsuc850.mbn` | 1 |
| `qcom/x1e80100/ASUSTeK/vivobook-s15/qcdxkmsuc8380.mbn` | 1 |
| `qcom/x1e80100/ASUSTeK/zenbook-a14/qcdxkmsuc8380.mbn` | 1 |
| `qcom/x1e80100/HONOR/MRO-XXX/qcdxkmsuc8380.mbn` | 1 |
| `qcom/x1e80100/LENOVO/91B6/qcdxkmsuc8380.mbn` | 1 |
| `qcom/x1e80100/Medion/sprchrgd-14-s1/qcdxkmsuc8380.mbn` | 1 |
| `qcom/x1e80100/dell/inspiron-14-plus-7441/qcdxkmsuc8380.mbn` | 1 |
| `qcom/x1e80100/dell/latitude-7455/qcdxkmsuc8380.mbn` | 1 |
| `qcom/x1e80100/hp/elitebook-ultra-g1q/qcdxkmsuc8380.mbn` | 1 |
| `qcom/x1e80100/hp/omnibook-x14/qcdxkmsuc8380.mbn` | 1 |
| `qcom/x1p42100/ASUSTeK/vivobook-s15/qcdxkmsucpurwa.mbn` | 1 |
| `qcom/x1p42100/LENOVO/21NH/qcdxkmsucpurwa.mbn` | 1 |
| `qcom/x1p42100/Microsoft/Surface12/qcdxkmsucpurwa.mbn` | 1 |
| `qcom/x1p42100/hp/omnibook-x14/qcdxkmsucpurwa.mbn` | 1 |
| `samsung,ams495qa01` | 1 |
| `starry,himax83102-j02` | 1 |
| `starry,ili9882t` | 1 |
| `wanchanglong,w552793baa` | 1 |
| `xinpeng,xpp055c272` | 1 |

## Sound

What the machines expected to start can be expected to play, by their best sound card. Without a profile of `alsa-ucm-conf`, the sound server knows neither which controls open the way to an output nor when headphones are plugged in, and many cards stay silent. A machine counted for HDMI may have an analog output too, without a profile.

| Sound | Machines |
|---|---|
| Speakers and headphones, and the jack switches between them | 82 |
| One kind of analog output, with a profile | 37 |
| Speakers and headphones, without a jack that the profile knows | 6 |
| Only HDMI, DisplayPort or S/PDIF, which need no profile | 111 |
| Without a profile | 5 |
| Without a driver or the firmware of a part | 33 |
| Only HDMI or S/PDIF, without a driver of a part | 26 |
| No sound card that the command knows | 13 |

### Speakers and headphones, and the jack switches between them

| Driver | Card | Outputs named in the device tree | Machines |
|---|---|---|---|
| `SC7180` | `sc7180-rt5682-max98357a-1mic` | speakers, headphones | 27: Google Homestar (rev2); Google Homestar (rev3); Google Homestar (rev4+); Google Lazor (rev1 - 2); Google Lazor (rev1 - 2) with KB Backlight; Google Lazor (rev1 - 2) with LTE; Google Lazor (rev3 - 8); Google Lazor (rev3 - 8) with KB Backlight; Google Lazor (rev3 - 8) with LTE; Google Lazor (rev9); Google Lazor (rev9) with KB Backlight; Google Lazor (rev9) with LTE; Google Lazor Limozeen (rev4 - rev8); Google Lazor Limozeen (rev9); Google Lazor Limozeen without Touchscreen (rev4); Google Lazor Limozeen without Touchscreen (rev5 - rev8); Google Lazor Limozeen without Touchscreen (rev9); Google Pazquel (Parade); Google Pazquel (Parade,LTE); Google Pazquel (TI); Google Pazquel (TI,LTE); Google Quackingstick (rev0+); Google Quackingstick (rev0+) with LTE; Google Trogdor (rev1+); Google Trogdor (rev1+) with LTE; Google Wormdingler rev1+ BOE panel board; Google Wormdingler rev1+ INX panel board |
| `mt8183_mt6358_t` | `mt8183_mt6358_ts3a227_max98357` | speakers, headphones | 12: Google burnet board; Google cozmo board; Google juniper sku16 board; Google kappa board; Google kenzo sku17 board; Google pico board; Google pico6 board; Google willow board sku1; MediaTek kodama sku16 board; MediaTek kodama sku272 board; MediaTek kodama sku288 board; MediaTek kodama sku32 board |
| `SC7180` | `sc7180-rt5682s-max98357a-1mic` | speakers, headphones | 10: Google Kingoftown; Google Lazor (rev10+); Google Lazor (rev10+) with KB Backlight; Google Lazor (rev10+) with LTE; Google Lazor Limozeen (rev10+); Google Lazor Limozeen without Touchscreen (rev10+); Google Pazquel (Parade,LTE); Google Pazquel (Parade,WIFI-only); Google Wormdingler rev1+ (BOE, rt5682s); Google Wormdingler rev1+ (INX, rt5682s) |
| `SC7180` | `sc7180-rt5682-max98357a-2mic` | speakers, headphones | 6: Google Pompom (rev1); Google Pompom (rev1) with LTE; Google Pompom (rev2); Google Pompom (rev2) with LTE; Google Pompom (rev3+); Google Pompom (rev3+) with LTE |
| `mt8183_da7219_r` | `mt8183_da7219_rt1015p` | speakers, headphones | 6: Google fennel sku1 board; Google fennel sku6 board; Google fennel14 sku0 board; Google katsu board; Google makomo sku0 board; MediaTek kakadu board |
| `rk3399-gru-soun` | `rk3399-gru-sound` |  | 5: Google Bob; Google Kevin; Google Scarlet |
| `mt8183_mt6358_t` | `mt8183_mt6358_ts3a227_rt1015p` | speakers, headphones | 3: Google fennel sku7 board; Google fennel14 sku2 board; Google makomo sku1 board |
| `mt8183_da7219_m` | `mt8183_da7219_max98357` | speakers, headphones | 2: Google damu board; Google willow board sku0 |
| `simple-card` | `rk817_ext` | speakers, headphones | 2: Anbernic RG353PS; GameForce Chi |
| `x1e80100` | `X1E80100-CRD` | speakers, headphones | 2: Qualcomm Technologies, Inc. X1E80100 CRD; Qualcomm Technologies, Inc. X1P42100 CRD |
| `x1e80100` | `X1E80100-EVK` | speakers, headphones | 2: Qualcomm Technologies, Inc. Hamoa IoT EVK; Qualcomm Technologies, Inc. Purwa IoT EVK |
| `x1e80100` | `X1E80100-LENOVO-Thinkpad-T14s` | speakers, headphones | 2: Lenovo ThinkPad T14s Gen 6 (LCD); Lenovo ThinkPad T14s Gen 6 (OLED) |
| `sc8280xp` | `SC8280XP-LENOVO-X13S` | speakers, headphones | 1: Lenovo ThinkPad X13s |
| `simple-card` | `rockchip,es8316-codec` | speakers, headphones | 1: Pine64 Pinebook Pro |
| `x1e80100` | `X1E001DE-DEVKIT` | headphones | 1: Qualcomm Technologies, Inc. X1E001DE Snapdragon Devkit for Windows |

### One kind of analog output, with a profile

| Driver | Card | Outputs named in the device tree | Machines |
|---|---|---|---|
| `rk3588-es8316` | `rk3588-es8316` | headphones | 14: ArmSoM Sige7; ArmSoM W3; CoolPi CM5 GenBook; RK3588 CoolPi CM5 EVB; RK3588S CoolPi 4 Model B; Radxa ROCK 5 ITX; Radxa ROCK 5A; Radxa ROCK 5B; Radxa ROCK 5B+; Radxa ROCK 5C; Radxa ROCK 5T |
| `gx-sound-card` | `P230-Q200` | line out | 9: Amlogic Meson GXM (S912) Q200 Development Board; Amlogic Meson GXM (S912) Q201 Development Board; Beelink GT1 Ultimate; MeCool KIII Pro; Minix Neo U9-H; Tanix TX9 Pro; Tronsmart Vega S96; Ugoos AM3; WeTek Core 2 |
| `SC7180` | `sc7180-adau7002-max98357a` | speakers | 4: Google CoachZ (rev1 - 2); Google CoachZ (rev1 - 2) with LTE; Google CoachZ (rev3+); Google CoachZ (rev3+) with LTE |
| `apq8096` | `DB820c` |  | 2: Qualcomm Technologies, Inc. DB820c |
| `mt8183_mt6358_t` | `mt8183_mt6358_ts3a227_max98357` | speakers | 2: MediaTek krane sku0 board; MediaTek krane sku176 board |
| `mt8183_mt6358_t` | `mt8183_mt6358_ts3a227_rt1015p` | speakers | 2: Google katsu sku38 board; MediaTek kakadu board sku22 |
| `sdm845` | `DB845c` | speakers | 2: Thundercomm Dragonboard 845c |
| `gx-sound-card` | `LIBRETECH-PC` | speakers | 1: Libre Computer AML-S912-PC |
| `x1e80100` | `X1E80100-LENOVO-Yoga-Slim7x` | speakers | 1: Lenovo Yoga Slim 7x |

### Speakers and headphones, without a jack that the profile knows

| Driver | Card | Outputs named in the device tree | Machines |
|---|---|---|---|
| `DB410c` | `DB410c` |  | 3: Qualcomm Technologies, Inc. APQ 8016 SBC |
| `simple-card` | `rk817_ext` | headphones | 3: Powkiddy RGB10MAX3; Powkiddy RGB20SX; Powkiddy RGB30 |

### Without a profile

| Driver | Card | Outputs named in the device tree | Machines |
|---|---|---|---|
| `gx-sound-card` | `KHADAS-VIM2` |  | 1: Khadas VIM2 |
| `gx-sound-card` | `NEXBOX-A1` |  | 1: NEXBOX A1 |
| `samsung-gt510` | `samsung-gt510` |  | 1: Samsung Galaxy Tab A 9.7 (2015) |
| `simple-card` | `RK3588 EVB1 Audio` | speakers, headphones | 1: Rockchip RK3588 EVB1 V10 Board |
| `simple-card` | `rockchip,es8388` | headphones | 1: Firefly Station M3 |

### Without a driver or the firmware of a part

| Driver | Card | Outputs named in the device tree | Machines |
|---|---|---|---|
| `sof-mt8186_rt10` | `sof-mt8186_rt1019_rt5682s` | speakers, headphones | 12: Google Magneton board; Google Ponyta sku0 board; Google Ponyta sku1 board; Google Rusty board; Google Steelix board; Google Tentacool board; Google Tentacruel board |
| `sof-mt8186_rt56` | `sof-mt8186_rt5650` | speakers, headphones | 3: Google chinchou CZ1104CM2A/CZ1204CM2A; Google chinchou CZ1104FM2A/CZ1204FM2A; Google chinchou CZ1104FM2A/CZ1204FM2A/CZ1104CM2A/CZ1204CM2A |
| `axg-sound-card` | `ODROID-N2` | line out | 2: Hardkernel ODROID-N2; Hardkernel ODROID-N2Plus |
| `qcm2290` | `Qualcomm-RB1-WSA8815-Speaker-DMIC0` | speakers | 2: Qualcomm Technologies, Inc. Robotics RB1 |
| `axg-sound-card` | `BPI-M5` | line out | 1: Banana Pi BPI-M5 |
| `axg-sound-card` | `LC-ALTA` | line out | 1: Libre Computer AML-A311D-CC Alta |
| `axg-sound-card` | `LC-SOLITUDE` | line out | 1: Libre Computer AML-S905D3-CC Solitude |
| `axg-sound-card` | `MNT-REFORM2-BPI-CM4` | speakers, headphones | 1: MNT Reform 2 with BPI-CM4 Module |
| `axg-sound-card` | `SEI510` |  | 1: SEI Robotics SEI510 |
| `axg-sound-card` | `SEI610` |  | 1: SEI Robotics SEI610 |
| `axg-sound-card` | `U200` | line out | 1: Amlogic Meson G12A U200 Development Board |
| `samsung-a2015` | `samsung-a2015` |  | 1: Samsung Galaxy Tab A 8.0 (2015) |
| `simple-card` | `realtek,rt5616-codec` | headphones | 1: FriendlyElec CM3588 NAS |
| `simple-card` | `realtek,rt5651-codec` | headphones | 1: OPEN AI LAB EAIDK-610 |
| `simple-card` | `rockchip_es8323` | speakers, headphones | 1: Firefly ITX-3588J |
| `sof-mt8186_rt56` | `sof-mt8186_rt5650` | headphones | 1: Google squirtle board |
| `sof-mt8186_rt56` | `sof-mt8186_rt5682s_max98360` | speakers, headphones | 1: Google Voltorb board |
| `x1e80100` | `X1E80100-QCP` | speakers, headphones | 1: Qualcomm Technologies, Inc. X1E80100 QCP |

### Only HDMI or S/PDIF, without a driver of a part

| Driver | Card | Outputs named in the device tree | Machines |
|---|---|---|---|
| `axg-sound-card` | `A95XF3-AIR` |  | 2: Shenzhen CYX Industrial Co., Ltd A95XF3-AIR |
| `axg-sound-card` | `BPI-M2S` |  | 2: BananaPi M2S |
| `axg-sound-card` | `DREAMBOX` |  | 2: Dreambox One; Dreambox Two |
| `axg-sound-card` | `KHADAS-VIM3` |  | 2: Khadas VIM3 |
| `axg-sound-card` | `X96-AIR` |  | 2: Shenzhen Amediatech Technology Co., Ltd X96 Air |
| `axg-sound-card` | `fbx8am` |  | 2: Freebox Player Pop |
| `axg-sound-card` | `BPI-CM4IO` |  | 1: BananaPi BPI-CM4IO Baseboard with BPI-CM4 Module |
| `axg-sound-card` | `BPI-M2-PRO` |  | 1: Banana Pi BPI-M2-PRO |
| `axg-sound-card` | `G12B-KHADAS-VIM3L` |  | 1: Khadas VIM3L |
| `axg-sound-card` | `GSKING-X` |  | 1: Beelink GS-King X |
| `axg-sound-card` | `GTKING` |  | 1: Beelink GT-King |
| `axg-sound-card` | `GTKING-PRO` |  | 1: Beelink GT-King Pro |
| `axg-sound-card` | `H96-MAX` |  | 1: Shenzhen Haochuangyi Technology Co., Ltd H96 Max |
| `axg-sound-card` | `ODROID-C4` |  | 1: Hardkernel ODROID-C4 |
| `axg-sound-card` | `ODROID-HC4` |  | 1: Hardkernel ODROID-HC4 |
| `axg-sound-card` | `ODROID-N2L` |  | 1: Hardkernel ODROID-N2L |
| `axg-sound-card` | `RADXA-ZERO` |  | 1: Radxa Zero |
| `axg-sound-card` | `RADXA-ZERO2` |  | 1: Radxa Zero2 |
| `axg-sound-card` | `UGOOS-AM6` |  | 1: Ugoos AM6 |
| `axg-sound-card` | `X96-MAX` |  | 1: Shenzhen Amediatech Technology Co., Ltd X96 Max |

### One step away from sound

Cards that lack a single driver, or a single file of firmware.

| Device or file | Machines |
|---|---|
| `amlogic,g12a-audio-clkc` | 22 |
| `amlogic,sm1-audio-clkc` | 11 |
| `qcom,qcm2290-lpass-lpi-pinctrl` | 2 |
| `everest,es8323` | 1 |
| `nxp,tfa9895` | 1 |
| `qcom/x1e80100/X1E80100-QCP-tplg.bin` | 1 |
| `realtek,rt5616` | 1 |
| `realtek,rt5651` | 1 |

## Left out

By the first thing they lack in their device tree.

| Reason | Machines |
|---|---|
| Without storage | 150 |
| Without a USB port | 64 |
| Without a screen or an output for one | 656 |
| Without a GPU | 25 |
| With a GPU that stops before OpenGL ES 3 | 215 |
