// The limits of every display mode in one place. The settings, the AMD editor, a session and
// its recovery all ask here, so none of them accepts a size that another one refuses.
// Whether a screen really offers a mode is for Windows to say. These only bound the numbers.
use crate::Mode;

// Version 1.3.0 had the same smallest size. VALORANT itself may offer fewer.
const SMALLEST:[u32;2]=[640,480];
const LARGEST:[u32;2]=[8192,4320];
fn between([w,h]:[u32;2],least:[u32;2])->bool{
    (least[0]..=LARGEST[0]).contains(&w) && (least[1]..=LARGEST[1]).contains(&h) && w>=h
}
// A desktop that a session starts from and returns to. Windows itself needs 800 x 600.
pub fn desktop([w,h,hz,bits]:Mode)->bool{
    between([w,h],[800,600]) && (23..=600).contains(&hz) && bits==32
}
// A size that can be entered for the game.
pub fn size(wanted:[u32;2])->bool{between(wanted,SMALLEST)}
// A mode for the game on that desktop. It keeps the refresh rate and the colours.
pub fn game(mode:Mode,on:Mode)->bool{
    desktop(on) && size([mode[0],mode[1]]) && mode[0]<=on[0] && mode[1]<=on[1] && mode[2..]==on[2..]
}
// A size for the resolution list of an AMD driver, which keeps four digits for each number.
// Nothing may be added there that a session would refuse afterwards.
pub fn amd([w,h]:[u32;2],on:Mode)->bool{
    game([w,h,on[2],on[3]],on) && w%2==0 && h%2==0 && w<=9999 && h<=9999
}
// An entry of that list. 1.3.0 also added sizes that are taller than wide.
pub fn amd_entry([w,h]:[u32;2])->bool{w>=SMALLEST[0] && h>=SMALLEST[1] && w%2==0 && h%2==0}
// A size that earlier versions may have saved. Unusable ones are not offered, but they are
// no reason to treat the whole settings file as damaged.
pub fn stored([w,h]:[u32;2])->bool{
    (SMALLEST[0]..=8192).contains(&w) && (SMALLEST[1]..=8192).contains(&h)
}
// The recovery record of a session: its desktop, its stretch and the mode that Windows had
// saved. A stretch in the last place would be restored as the desktop.
pub fn record(on:Mode,stretch:Mode,saved:Mode)->bool{
    game(stretch,on) && desktop(saved) && (stretch[..2]==on[..2] || saved[..2]!=stretch[..2])
}

#[cfg(test)]
mod tests{
    use super::*;
    const ON:Mode=[2560,1600,165,32];
    // Every limit with both of its neighbours.
    const EDGES:[u32;29]=[0,1,479,480,481,599,600,601,639,640,641,767,768,799,800,801,1199,1200,1599,1600,1601,2559,2560,2561,4319,4320,4321,8192,8193];
    fn sizes()->impl Iterator<Item=[u32;2]>{EDGES.into_iter().flat_map(|w|EDGES.into_iter().map(move |h|[w,h]))}
    #[test] fn a_desktop_has_its_own_limits(){
        for [w,h] in sizes(){
            let fine=(800..=8192).contains(&w) && (600..=4320).contains(&h) && w>=h;
            assert_eq!(desktop([w,h,60,32]),fine,"{w} {h}");
        }
        for (hz,fine) in [(0,false),(22,false),(23,true),(59,true),(600,true),(601,false)]{assert_eq!(desktop([1920,1080,hz,32]),fine,"{hz}");}
        for bits in [0,8,16,24,31,33,64]{assert!(!desktop([1920,1080,60,bits]));}
    }
    #[test] fn what_one_part_accepts_no_other_part_refuses(){
        for [w,h] in sizes(){
            let text=format!("{w}x{h}");
            // The editor reads exactly the sizes that a session can use on a large enough desktop.
            assert_eq!(crate::preferences::dimensions(&text),size([w,h]).then_some([w,h]),"{text}");
            assert!(!size([w,h]) || stored([w,h]),"{text}");
            for on in [ON,[1920,1080,60,32],[800,600,60,32],[8192,4320,60,32]]{
                let mode=[w,h,on[2],on[3]];
                assert_eq!(game(mode,on),size([w,h]) && w<=on[0] && h<=on[1],"{text} {on:?}");
                // Everything added to a driver can be selected, and everything selected recovered.
                assert!(!amd([w,h],on) || game(mode,on) && amd_entry([w,h]),"{text} {on:?}");
                assert_eq!(record(on,mode,on),game(mode,on),"{text} {on:?}");
            }
        }
    }
    #[test] fn a_game_mode_keeps_rate_and_colours(){
        assert!(game([2320,1600,165,32],ON) && game(ON,ON));
        for other in [[2320,1600,60,32],[2320,1600,165,16],[2562,1600,165,32],[2320,1602,165,32]]{assert!(!game(other,ON),"{other:?}");}
        // Nothing fits a desktop that cannot be restored.
        assert!(!game([640,480,60,16],[1920,1080,60,16]) && !game([640,480,60,32],[640,480,60,32]));
    }
    #[test] fn older_entries_and_settings_stay_usable(){
        for [w,h] in sizes(){
            let even=w%2==0 && h%2==0;
            // 1.3.0 added any even size from 640 x 480 up, and only that may be undone.
            assert_eq!(amd_entry([w,h]),w>=640 && h>=480 && even,"{w} {h}");
            // Beta 5 saved any size up to 8192 in both directions.
            assert_eq!(stored([w,h]),(640..=8192).contains(&w) && (480..=8192).contains(&h),"{w} {h}");
        }
        assert!(amd_entry([1080,1920]) && stored([1080,1920]) && !size([1080,1920]));
    }
    #[test] fn a_record_never_returns_to_the_stretch(){
        let stretch=[2320,1600,165,32];
        for (saved,fine) in [(ON,true),([2560,1600,60,32],true),([1920,1080,60,32],true),(stretch,false),([2320,1600,60,32],false),([640,480,60,32],false)]{
            assert_eq!(record(ON,stretch,saved),fine,"{saved:?}");
        }
        // Without a stretch there is nothing to mix up.
        assert!(record(ON,ON,ON) && record(ON,ON,[2560,1600,60,32]));
    }
}
