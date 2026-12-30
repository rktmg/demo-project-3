use yamaar_app::gui::Shell;
use yamaar_gfx::Point;
use yamaar_ui::*;
fn main() {
    let mut sh = Shell::headless(1280, 800, 1.0, Theme::studio());
    sh.ui.invalidate_all();
    println!("first {:?}", sh.render());
    sh.tick_to(10.0);
    println!("idle tick {:?}", sh.render());
    let p = sh.ui.rect(sh.demo.ids.record).center();
    sh.feed(&Event::MouseMove { pos: p });
    println!("hover {:?}", sh.render());
    sh.tick_to(40.0);
    println!("tick {:?}", sh.render());
    sh.tick_to(700.0);
    println!("tooltip {:?}", sh.render());
    sh.feed(&Event::MouseMove {
        pos: Point::new(p.x + 100.0, p.y),
    });
    println!("move {:?}", sh.render());
}
