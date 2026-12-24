//! How far a vehicle is likely to have been driven before the player gets in.

const METRES_PER_MILE: f64 = 1609.344;

/// Broad age and condition of a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wear {
    Exotic,
    Premium,
    Modern,
    Used,
    /// Also the models that serve as taxis, which look the same to the mod as private ones.
    Old,
    Classic,
    Work,
    Bike,
    OldBike,
    /// Bicycles, boats, off-road toys and slow machines.
    Light,
}

impl Wear {
    /// The typical distance in miles, and how widely vehicles spread around it. About two in
    /// three vehicles fall between `typical / e^spread` and `typical * e^spread`.
    fn spread(self) -> (f64, f64) {
        match self {
            Self::Exotic => (800.0, 1.0),
            Self::Premium => (9_000.0, 0.9),
            Self::Modern => (25_000.0, 0.9),
            Self::Used => (200_000.0, 0.25),
            Self::Old => (225_000.0, 0.5),
            Self::Classic => (150_000.0, 0.4),
            Self::Work => (400_000.0, 0.36),
            Self::Bike => (9_000.0, 0.9),
            Self::OldBike => (37_000.0, 0.6),
            Self::Light => (550.0, 1.0),
        }
    }
}

fn wear(model: u32) -> Wear {
    MODELS
        .iter()
        .find(|(_, models)| models.contains(&model))
        .map_or(Wear::Modern, |(wear, _)| *wear)
}

/// The starting distance in metres. The same model and plate always give the same answer.
pub fn starting_metres(model: u32, plate: &str) -> f64 {
    let (typical, spread) = wear(model).spread();
    // FNV-1a, then SplitMix64 for the draws.
    let mut seed = model
        .to_le_bytes()
        .iter()
        .chain(plate.as_bytes())
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        });
    let mut draw = || {
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    };
    // Four draws summed are close enough to a bell curve, scaled to a deviation of 1.
    let bell = (draw() + draw() + draw() + draw() - 2.0) * 3.0_f64.sqrt();
    (typical * (spread * bell).exp()).clamp(5.0, 1_500_000.0) * METRES_PER_MILE
}

/// Build 1.0.2.1 model hashes, as `drivecam::vehicle_model_hash` reads them.
#[rustfmt::skip]
const MODELS: &[(Wear, &[u32])] = &[
    (
        Wear::Exotic,
        &[
            0x6B15_6C7C, // emerus
            0x497E_0C3B, // furia
            0xCE88_602D, // italirsx
            0xF58B_4E42, // ragno
            0x0225_A12A, // tempesta
            0xB640_027A, // thrax
            0xE5AC_CBE0, // vitello
            0x92AC_9F01, // zorrusso
        ],
    ),
    (
        Wear::Premium,
        &[
            0x616D_25F4, // akane
            0xEFC4_0711, // animus
            0x9E76_DE37, // banshee
            0x7420_4E80, // carbonizzare
            0x0C6D_8F2C, // chavosxs
            0x18DF_81F2, // comet7
            0x8026_627D, // coquette
            0x3405_B7E9, // coquette4
            0x0586_6BAD, // cypher
            0xED35_894A, // drafter
            0x4214_C243, // fr36
            0xD3E3_CCE2, // growler
            0x91B0_BE04, // jugular
            0xBDAF_E9F0, // neon
            0x0C5C_C67D, // paragon
            0x1A44_A7F7, // penumbra
            0xE8E6_E83C, // raiden
            0x78ED_53FF, // schafter3
            0x1EEE_AB2F, // schafters
            0x3ED6_1D3E, // spritz
            0x0B6B_7ED5, // sugoi
            0x41C9_4862, // sultan
            0xF0D8_79DD, // tailgater2
            0x5E82_D608, // vectre
            0x186F_2E11, // vstr
            0x1208_432D, // wymankitcar
            0xD618_0FB1, // pmp700
            0x1F9B_B986, // shifter
            0x2B2E_9C3F, // windsor2
            0xBC79_92D1, // zion2
            0x7F00_8CCF, // astron
            0xE6B8_203D, // baller8
            0xD197_8A5C, // dubsta
            0xAF05_44CA, // jubilee
            0xF6F8_963D, // reblagts
            0xED97_1FF4, // schutzen
            0xCC17_886A, // toros
            0x2BBA_B2AD, // xls
        ],
    ),
    (
        Wear::Modern,
        &[
            0xFF88_4488, // bogan
            0x5D52_8CAE, // buffalo6
            0xB238_0F78, // dominator
            0xB7CC_F553, // dominator7
            0xD381_CA0C, // dominator9
            0x9626_C217, // gauntlet4
            0x462A_23E1, // vigero3
            0x06FD_ECD2, // asterope2
            0xF335_D9C2, // clarion
            0xBA96_80C7, // intruder
            0x2D34_D472, // meritlx
            0xC0F2_E29E, // primo
            0x30CA_5AC0, // willard
            0xDCD6_5192, // aphid
            0x7E9F_7092, // greta
            0xD55E_D8B4, // iota
            0x3FEF_4C16, // lowline
            0x2979_07DC, // tao
            0x4573_7BDD, // vivanite
            0x2114_14ED, // aleutian
            0xB763_F034, // allander
            0xBED1_EB5F, // baller2
            0x8610_3679, // cavalcade3
            0x0483_CB0F, // dorado
            0xEE3C_CE80, // granger
            0x490A_96D5, // granger3600lx
            0xBD25_69E2, // gresleyxt
            0xD376_E60B, // landstalker2
            0x400D_352A, // mesa
            0xD879_B1C4, // montagne
            0x37DD_851F, // montagnexl
            0xB4C3_3611, // kamacho
            0x6DF2_B209, // marshall
            0x10F9_C5D6, // riata
            0xEE9C_8D03, // bison
            0x9079_F6FE, // bison1800
            0xD609_6AE5, // bison3800
            0x56CB_AFCB, // caracara4x4
            0x8CD8_CB2C, // contender
            0x19B7_3731, // guardiantx2
            0x916C_3935, // montagnepu
            0x504C_B073, // reclaimer
            0x485D_F7C9, // sandking_4dr
            0x3E5F_F14F, // sandkingxt
            0xE590_C2EB, // yosemite1500
            0xC4BD_E3DB, // riot
            0xC5BB_63B7, // bus2_dmg
            0x63CA_99C1, // bus2_frag
        ],
    ),
    (
        Wear::Used,
        &[
            0xE719_C563, // elegy
            0x77B5_5D68, // grouse
            0x69E2_278E, // penumbraff
            0xFE63_D53A, // buffalo
            0x222F_408B, // feroci
            0xD9E0_599E, // stanier
            0x13A6_E565, // boxville
            0xC086_7BE1, // burrito
            0xF23F_E089, // rumpo
            0xFD71_2CE6, // speedo
            0x6317_A450, // taco
        ],
    ),
    (
        Wear::Old,
        &[
            0xB328_AF2C, // futo
            0xE46E_0D83, // impaler5
            0xBE0A_4AFA, // impaler6
            0xA9E9_4CCE, // manana
            0xDAD5_745B, // phoenix
            0x1248_CA3A, // ruiner
            0x2096_2239, // tulip2
            0xA869_BA29, // arcturus
            0x06EA_CA67, // emperor
            0x21CE_01E2, // lasso
            0x26C0_24CC, // moocher
            0xD970_FC62, // parkland
            0x2349_C98F, // stanierg2
            0x0E35_B891, // trotter
            0x5076_A5DE, // woodland
            0x2320_1EB3, // patriot3
            0xCD97_F52C, // hellion
            0x0353_3C75, // rancher
            0x48F1_A02C, // rebel
            0x2CD2_E727, // riataclassic
            0xC058_FD02, // bison4
            0xFB88_898F, // bison900
            0x5D44_2414, // bobcatxl
            0xF4F3_2CE5, // declasse500
            0xB8A9_CFAD, // ganado
            0xB47C_0A26, // reclaimerclassic
            0xEF39_491E, // walton
            0x9FAE_DEE9, // yosemite
            0x07A2_8EDC, // journey
            0x03F7_6A66, // minivan
            0x7633_9500, // youga2
            0xD726_5F71, // yougaxl
        ],
    ),
    (
        Wear::Classic,
        &[
            0xDC20_8C27, // blista2
            0x0637_077C, // cheetah2
            0x9EDB_AE35, // cometretro
            0xBD18_A62C, // coquette2
            0x417C_82BA, // infernus2
            0x355A_3150, // mambagt
            0xFB9A_E09A, // sentinelclassic2
            0x59FF_2889, // sungrazer
            0xBA1A_9AC3, // transgressor
            0x19DC_7A1A, // buccaneer
            0x9631_8472, // chino
            0xBEB4_5423, // devanity
            0x8597_B199, // deviant
            0x99AA_0B25, // dominatorclassic
            0x8537_830E, // gauntlet5
            0x93B8_16BD, // hermes
            0xC0A6_06B0, // hustler
            0x7434_5147, // picador
            0x7A67_6095, // slamvan
            0xD2BC_F538, // stallion
            0x2901_4981, // stanier55
            0x9EC0_9232, // tulip
            0x6914_F0A4, // vamos
        ],
    ),
    (
        Wear::Work,
        &[
            0xE56C_976B, // annihilator
            0x7D2E_6F77, // buzzard
            0xEB40_B641, // cargobob
            0xA39B_720E, // maverick
            0x62AB_C578, // seasparrow
            0x1009_EB57, // supervolito
            0x2C21_A79A, // swift
            0xE14D_BC67, // volatus
            0xEDA7_D841, // 216cstreamer
            0x2DB4_DECF, // airmule
            0x20DA_F34D, // dodo
            0x25B9_44EE, // duster
            0x3E97_0344, // duster2
            0xD68E_4625, // jet
            0x5524_5200, // jet2
            0x9075_2BED, // mallard
            0x0ADD_FD54, // mammatus
            0x7813_3705, // nimbus
            0xB58E_0BC1, // shamal
            0xA710_2573, // ambulance
            0xFC04_1E6D, // ambulance2
            0xF077_6A5B, // firetruk2
            0xF9A3_0ABA, // polmav
            0x79E6_C06B, // benson
            0x112B_2F92, // biff
            0xFF75_BABB, // hauler
            0xA9DA_8B26, // mb210
            0x732E_594F, // mule
            0x3DCC_6CD0, // packer
            0xC306_C197, // phantom3
            0x5672_9DC4, // stockade
            0x366C_4081, // dump
            0x5595_F855, // rubble
            0x832F_BD74, // tiptruck
            0x3830_E800, // airbus
            0xB6B0_AC27, // bus2
            0x2D5C_EE43, // coach
            0x589C_7CA0, // rentalbus
            0x8B32_861B, // shuttle
            0x190D_B6FC, // towtruck
        ],
    ),
    (
        Wear::Bike,
        &[
            0xBF76_7611, // alvinov1
            0x2C47_0C9D, // avarus
            0x4343_839E, // blade500
            0x0A83_4213, // carbonrs
            0xB7DA_49A8, // double
            0x09DD_0B2F, // esskey
            0x87F9_A2F4, // fcr
            0x7EB6_609D, // lectro
            0xCEAD_EC47, // manchez
            0x28B7_274C, // nightblade2
            0xE368_EF47, // nimbe
            0x0A39_59A0, // pulsebike
            0x55AC_74DB, // sanchez
            0xDE95_0BC5, // sfb1000
            0xC8D2_2DEC, // sovereign107
            0x403D_7B74, // zombieb
        ],
    ),
    (
        Wear::OldBike,
        &[
            0xEF20_12C2, // cliffhanger
            0x2176_A9D4, // enduro
        ],
    ),
    (
        Wear::Light,
        &[
            0x025A_B2FE, // bandito
            0x616D_0EAA, // bfinjection4
            0xD416_F987, // blast
            0x7C9E_3BBB, // blazer4
            0xFF3F_AC68, // crawler
            0xC1E1_38AA, // dominatorbuggy
            0x11CB_BCFF, // dzy200
            0x93D0_A997, // dzy80
            0x7B40_7545, // outlaw
            0x4C37_F874, // swamp
            0xC529_3143, // verus
            0x9497_0469, // wastelander
            0x4361_6BCB, // bmx
            0xE300_DA7F, // cruiser
            0x8339_4E3E, // crusher
            0x3C51_3F9A, // eboost
            0xE143_AFD4, // erode
            0x8AB0_8763, // lombike
            0x0F14_6E14, // mobilityscooter
            0xD69C_586C, // scorcher
            0xE7AA_E4AF, // tribike
            0x2551_992E, // wheelchair
            0x5B24_5C35, // airgator
            0xB42C_C155, // azure
            0xAC78_97A2, // bombora
            0x8B1D_0469, // calder
            0xE4DF_ABBB, // crake
            0xDAEE_0460, // cretacean
            0x66E7_DC59, // dibnah
            0x9165_7C2A, // dinghy
            0x49A9_3C6F, // flatdeck
            0x1CBF_2B96, // fortune
            0xBE07_D567, // hemming
            0x72B9_9471, // inflatableflamingo
            0x89DA_A389, // inflatabletowring
            0x4056_5342, // jetmax
            0x0B28_3C70, // kayak
            0x317A_C90C, // lurepredator
            0x7E06_5833, // marquis
            0xD28A_CF7A, // nepa
            0x8FD0_81F8, // pontoon
            0x722E_F2D7, // rhode
            0xCA42_BEF4, // seacab
            0x053F_1E1D, // seaenchantress
            0xD4DC_5EFF, // seashark
            0x1395_A464, // sedna
            0xA4FF_74E6, // shasa
            0x2466_0D3C, // skivvy
            0x31E0_F119, // speeder700gt
            0x83E7_E218, // squalo
            0xE110_FEDB, // torlan
            0xD56B_CBC0, // voyager
            0x08CE_965F, // yakuruna
            0xCB5D_E87C, // coastguard
            0x19E2_EBBD, // apc
            0x0E46_3889, // brigade
            0x0B14_40A1, // lazer
            0xECB6_A4E3, // rhino
            0xE35A_0E73, // ridgway
            0x90F3_264E, // valkyrie
            0x3A1C_19DE, // bulldozer
            0x90FA_5BEE, // crane
            0x1CA9_D5DE, // digger
            0xAA8F_013A, // forklift
            0x8A07_3FEB, // telehandler
            0x2CA0_BFD0, // airtug
            0x6928_CE2D, // caddy
            0xC18E_DF77, // caddy2
            0xB682_B9A9, // furrowtc2350
            0x14CF_5C1A, // golfcarthotrod
            0x2BBA_4F6F, // muckspreader
            0x901B_7F5C, // ripley
            0x5B0F_23AE, // sprayer
            0x322F_5E40, // spreader
            0x228F_B145, // tractor2
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    const VITELLO: u32 = 0xE5AC_CBE0;
    const EMPEROR: u32 = 0x06EA_CA67;
    const HAULER: u32 = 0xFF75_BABB;

    fn sorted_miles(model: u32) -> Vec<f64> {
        let mut miles: Vec<f64> = (0..2000)
            .map(|n| starting_metres(model, &format!("{n:08}")) / METRES_PER_MILE)
            .collect();
        miles.sort_by(f64::total_cmp);
        miles
    }

    #[test]
    fn every_model_is_listed_once() {
        let mut all: Vec<u32> = MODELS.iter().flat_map(|(_, m)| m.iter().copied()).collect();
        let listed = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), listed);
    }

    #[test]
    fn mileage_fits_the_kind_of_vehicle() {
        let (new, old) = (sorted_miles(VITELLO), sorted_miles(EMPEROR));
        assert!((700.0..900.0).contains(&new[1000]), "{}", new[1000]);
        assert!((80_000.0..120_000.0).contains(&old[100]), "{}", old[100]);
        assert!((450_000.0..600_000.0).contains(&old[1900]), "{}", old[1900]);
    }

    #[test]
    fn at_most_one_truck_in_200_passes_a_million_miles() {
        let truck = sorted_miles(HAULER);
        assert!(
            (170_000.0..230_000.0).contains(&truck[100]),
            "{}",
            truck[100]
        );
        assert!(
            (680_000.0..780_000.0).contains(&truck[1900]),
            "{}",
            truck[1900]
        );
        let over = (0..40_000)
            .filter(|n| starting_metres(HAULER, &format!("{n:08}")) >= 1e6 * METRES_PER_MILE)
            .count();
        assert!((40..=200).contains(&over), "{over} of 40000");
    }

    #[test]
    fn a_plate_always_gives_the_same_start() {
        let start = starting_metres(EMPEROR, "ABC 123");
        assert_eq!(start, starting_metres(EMPEROR, "ABC 123"));
        assert_ne!(start, starting_metres(EMPEROR, "ABC 124"));
    }
}
