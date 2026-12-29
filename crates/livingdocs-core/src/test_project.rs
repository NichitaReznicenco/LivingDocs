//! The test project: a made-up coffee shop with the client's documents, the technical
//! documentation and the code, mismatched on purpose, built into the app for the test mode. Its
//! files lie in `fixtures/`, a folder LivingDocs' own composer skips, so they never mix into the
//! packages of LivingDocs itself.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::analysis::{Layer, MismatchKind};
use crate::fake_edit_model::PreparedEdit;
use crate::fake_provider::{
    PreparedAnswers, PreparedItem, PreparedPair, PreparedPoint, PreparedSection,
};
use crate::git;

macro_rules! built_in {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../fixtures/test-project/", $path)))),*]
    };
}

/// Every file of the test project: its path in the project and its text.
pub const FILES: &[(&str, &str)] = built_in![
    "README.md",
    "CONTEXT.md",
    "package.json",
    "docs/architecture.md",
    "docs/adr/0001-orders-in-memory.md",
    "docs/specs/orders.md",
    "docs/client/README.md",
    "docs/client/project.md",
    "docs/client/features/F-001-order-at-counter.md",
    "docs/client/features/F-002-regular-guest-discount.md",
    "docs/client/features/F-003-payment.md",
    "docs/client/originals/brief.md",
    "docs/client/meetings/2026-11-10-kickoff.md",
    "src/menu.ts",
    "src/orders.ts",
    "src/discount.ts",
    "src/payment.ts",
    "src/delivery.ts",
    "src/tips.ts",
];

const CLIENT_DISCOUNT_FROM: &str =
    "Постоянный гость — тот, у кого уже было пять заказов; скидка действует с шестого заказа";
const CLIENT_DISCOUNT: &str = "Постоянный гость получает скидку 10% на весь заказ";
const DOCS_DISCOUNT: &str = "Постоянный гость получает скидку 5% на весь заказ.";
const CODE_DISCOUNT_FROM: &str = "const REGULAR_AFTER_ORDERS = 3;";
const CODE_DISCOUNT: &str = "const REGULAR_DISCOUNT = 0.15;";
const CLIENT_CARD: &str = "Оплата картой через терминал у стойки";
const DOCS_CARD: &str = "Оплата принимается наличными и картой.";
const CODE_CASH_ONLY: &str =
    "export type Payment = { orderId: number; method: \"cash\"; amount: number; change: number };";
const CLIENT_NO_DELIVERY: &str = "У кофейни нет курьеров, гости забирают заказ сами";
const CODE_DELIVERY: &str =
    "export function deliver(order: Order, address: string, distanceKm: number): Delivery {";
/// The whole of `src/delivery.ts`, which the edit on delivery takes away.
const CODE_DELIVERY_FILE: &str = "// Delivery of an order to the guest's address, with a fee by distance.\n\
     \n\
     import type { Order } from \"./orders\";\n\
     \n\
     const FEE_PER_KM = 40;\n\
     \n\
     export type Delivery = { orderId: number; address: string; fee: number };\n\
     \n\
     export function deliver(order: Order, address: string, distanceKm: number): Delivery {\n  \
     return { orderId: order.id, address, fee: Math.ceil(distanceKm) * FEE_PER_KM };\n\
     }";
const CODE_TIPS: &str = "export function withTip(total: number, percent: number): number {";
const DOCS_MODULES: &str = "| `payment` | Оплата заказа |";

const fn point(text: &'static str, quotes: &'static [&'static str]) -> PreparedPoint {
    PreparedPoint { text, quotes }
}

const fn item(
    kind: MismatchKind,
    text: &'static str,
    quotes: &'static [&'static str],
) -> PreparedItem {
    PreparedItem {
        kind,
        point: point(text, quotes),
    }
}

/// What the test mode's notebook answers on the test project: the mismatches planted in it, by
/// pair of layers, and the summary that names them.
pub static PREPARED_ANSWERS: PreparedAnswers = PreparedAnswers {
    analysis: &[
        PreparedPair {
            left: Layer::Client,
            right: Layer::TechDocs,
            items: &[item(
                MismatchKind::Contradiction,
                "заказчик даёт постоянному гостю скидку 10%, а в архитектуре записано 5%.",
                &[CLIENT_DISCOUNT, DOCS_DISCOUNT],
            )],
        },
        PreparedPair {
            left: Layer::Client,
            right: Layer::Code,
            items: &[
                item(
                    MismatchKind::Contradiction,
                    "заказчик просил скидку 10% с шестого заказа, а код даёт 15% уже с четвёртого.",
                    &[
                        CLIENT_DISCOUNT_FROM,
                        CLIENT_DISCOUNT,
                        CODE_DISCOUNT_FROM,
                        CODE_DISCOUNT,
                    ],
                ),
                item(
                    MismatchKind::Unimplemented,
                    "оплаты картой через терминал в коде нет: оплата принимается только наличными.",
                    &[CLIENT_CARD, CODE_CASH_ONLY],
                ),
                item(
                    MismatchKind::OutOfScope,
                    "заказчик вынес доставку за рамки, а в коде есть доставка с платой за километры.",
                    &[CLIENT_NO_DELIVERY, CODE_DELIVERY],
                ),
                item(
                    MismatchKind::Unrequested,
                    "в коде есть чаевые бариста, о которых заказчик не просил.",
                    &[CODE_TIPS],
                ),
            ],
        },
        PreparedPair {
            left: Layer::TechDocs,
            right: Layer::Code,
            items: &[
                item(
                    MismatchKind::Contradiction,
                    "в архитектуре скидка постоянному гостю 5%, а код даёт 15%.",
                    &[DOCS_DISCOUNT, CODE_DISCOUNT],
                ),
                item(
                    MismatchKind::Unimplemented,
                    "архитектура обещает оплату картой, а код принимает только наличные.",
                    &[DOCS_CARD, CODE_CASH_ONLY],
                ),
                item(
                    MismatchKind::Unrequested,
                    "модуля чаевых нет среди модулей архитектуры, а в коде он есть.",
                    &[DOCS_MODULES, CODE_TIPS],
                ),
            ],
        },
    ],
    summary: &[
        PreparedSection {
            heading: "Что просили",
            numbered: false,
            points: &[
                point(
                    "Заказчик просит скидку 10% постоянным гостям с шестого заказа и оплату наличными и картой.",
                    &[CLIENT_DISCOUNT_FROM, CLIENT_DISCOUNT, CLIENT_CARD],
                ),
                point("Доставку заказчик вынес за рамки.", &[CLIENT_NO_DELIVERY]),
            ],
        },
        PreparedSection {
            heading: "Что сделано",
            numbered: false,
            points: &[point(
                "Код считает скидку постоянному гостю и принимает оплату наличными со сдачей.",
                &[CODE_DISCOUNT, CODE_CASH_ONLY],
            )],
        },
        PreparedSection {
            heading: "Что расходится",
            numbered: false,
            points: &[
                point(
                    "Последняя сверка нашла расхождения между всеми тремя слоями.",
                    &[REPORT_DISCOUNT],
                ),
                point(
                    "Скидка: заказчик просит 10% с шестого заказа, в архитектуре — 5%, код даёт 15% уже с четвёртого.",
                    &[CLIENT_DISCOUNT, DOCS_DISCOUNT, CODE_DISCOUNT],
                ),
                point(
                    "Оплаты картой в коде нет, хотя её ждут и заказчик, и архитектура.",
                    &[CLIENT_CARD, DOCS_CARD, CODE_CASH_ONLY],
                ),
                point(
                    "В коде есть доставка, которую заказчик вынес за рамки, и чаевые, о которых он не просил.",
                    &[CODE_DELIVERY, CODE_TIPS],
                ),
            ],
        },
        PreparedSection {
            heading: "Что дальше",
            numbered: true,
            points: &[
                point(
                    "Согласовать скидку. 10%, 5% или 15%: слои говорят разное. Потом привести к решению архитектуру и код.",
                    &[],
                ),
                point(
                    "Добавить оплату картой. Её ждут и заказчик, и архитектура, а в коде её нет.",
                    &[],
                ),
                point(
                    "Решить про доставку и чаевые. Убрать их из кода или вынести на решение заказчика.",
                    &[],
                ),
            ],
        },
    ],
    summary_without_report: NO_ANALYSIS_YET,
};

/// What the test mode's edit model proposes on the test project: the discount brought to the
/// client's word in the architecture and the code, payment by card added, delivery taken away as
/// out of scope and the tips module written into the architecture, which leaves the client to
/// decide on tips; then one edit into the client's originals and one on a line long gone, so that
/// both kinds of refusal show.
pub static PREPARED_EDITS: &[PreparedEdit] = &[
    PreparedEdit {
        path: "docs/architecture.md",
        old_text: DOCS_DISCOUNT,
        new_text: "Постоянный гость получает скидку 10% на весь заказ с шестого заказа.",
        rationale: "Скидка — как просил заказчик в F-002: 10% с шестого заказа",
    },
    PreparedEdit {
        path: "src/discount.ts",
        old_text: CODE_DISCOUNT_FROM,
        new_text: "const REGULAR_AFTER_ORDERS = 5;",
        rationale: "Постоянный гость — после пяти заказов (REQ-004)",
    },
    PreparedEdit {
        path: "src/discount.ts",
        old_text: CODE_DISCOUNT,
        new_text: "const REGULAR_DISCOUNT = 0.1;",
        rationale: "Скидка постоянному гостю — 10% (REQ-005)",
    },
    PreparedEdit {
        path: "src/payment.ts",
        old_text: CODE_CASH_ONLY,
        new_text: "export type Payment = { orderId: number; method: \"cash\" | \"card\"; amount: number; change: number };\n\
                   \n\
                   export function payByCard(order: Order, terminal: (sum: number) => void): Payment {\n  \
                   terminal(order.total);\n  \
                   return { orderId: order.id, method: \"card\", amount: order.total, change: 0 };\n\
                   }",
        rationale: "Оплата картой через терминал у стойки (REQ-007)",
    },
    PreparedEdit {
        path: "src/delivery.ts",
        old_text: CODE_DELIVERY_FILE,
        new_text: "// Delivery is out of scope (OUT-01): guests take their orders at the counter.",
        rationale: "Доставку заказчик вынес за рамки (OUT-01)",
    },
    PreparedEdit {
        path: "docs/architecture.md",
        old_text: DOCS_MODULES,
        new_text: "| `payment` | Оплата заказа наличными и картой |\n| `tips` | Чаевые бариста сверх заказа |",
        rationale: "Записать в архитектуру модуль чаевых, который есть в коде",
    },
    PreparedEdit {
        path: "docs/client/originals/brief.md",
        old_text: "Скидку 10% нашим постоянным гостям",
        new_text: "Скидку 10% нашим постоянным гостям с шестого заказа",
        rationale: "Уточнить в письме, с какого заказа скидка",
    },
    PreparedEdit {
        path: "docs/specs/orders.md",
        old_text: "- **Скидка** — 5% от суммы заказа.",
        new_text: "- **Скидка** — 10% от суммы заказа с шестого заказа.",
        rationale: "Записать размер скидки в спеке",
    },
];

/// The summary's sections on mismatches and next steps while the analysis has not run yet, as the
/// real notebook is asked to put them: nothing it advises may rest on mismatches no one has found.
const NO_ANALYSIS_YET: &[PreparedSection] = &[
    PreparedSection {
        heading: "Что расходится",
        numbered: false,
        points: &[point(
            "Сверки ещё не было: отчёта о несоответствиях нет. Нажмите «Сверка», чтобы найти, где документация заказчика, техническая документация и код говорят разное.",
            &[],
        )],
    },
    PreparedSection {
        heading: "Что дальше",
        numbered: true,
        points: &[point(
            "Запустить «Сверка». По её отчёту станет видно, что согласовать и доделать в первую очередь.",
            &[],
        )],
    },
];

/// A line of the analysis's report on the discount, which the summary cites as its ground.
const REPORT_DISCOUNT: &str =
    "заказчик просил скидку 10% с шестого заказа, а код даёт 15% уже с четвёртого.";

const AUTHOR: &str = "LivingDocs";
const AUTHOR_EMAIL: &str = "test-project@livingdocs.local";
const FIRST_COMMIT: &str = "Тестовый проект LivingDocs";

/// Longer than the window lists the project's files and changes, which it does after every sync.
const LET_GO_WITHIN: Duration = Duration::from_secs(3);
const LET_GO_RETRY: Duration = Duration::from_millis(20);

/// Writes the test project into `root`, which must not exist yet; with git on the machine it
/// becomes a repository with one commit, so edits show as changes. Without git it stays a plain
/// folder. It is written beside `root` and renamed into place, so `root` is whole or absent: an
/// unpacking cut off midway never passes for the project.
pub fn unpack(root: &Path) -> io::Result<()> {
    let staging = sibling(root, "unpacking");
    remove_if_there(&staging)?;
    for (path, text) in FILES {
        let target = staging.join(path);
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(target, text)?;
    }
    git::commit_everything(&staging, AUTHOR, AUTHOR_EMAIL, FIRST_COMMIT);
    rename_once_let_go(&staging, root)
}

/// Why a reset did not happen.
#[derive(Debug, thiserror::Error)]
pub enum ResetError {
    /// Someone keeps a file of the project open, or works in its folder; nothing was touched.
    #[error("файлы тестового проекта заняты")]
    InUse,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Brings `root` back as built in, reports and summaries made there gone with the rest. The old
/// folder is moved aside first and moved back when the new one cannot be unpacked, so a reset
/// that fails leaves the project as it was rather than none. The folder moved aside is named
/// afresh each time, so one an earlier reset could not delete never stops the next. The window's
/// own reading of the project, or another program's, is waited for.
pub fn reset(root: &Path) -> Result<(), ResetError> {
    let removed = sibling(root, &format!("removed-{}", unique_suffix()));
    let moved_aside = match rename_once_let_go(root, &removed) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) if is_in_use(&error) => return Err(ResetError::InUse),
        Err(error) => return Err(error.into()),
    };
    if let Err(error) = unpack(root) {
        if moved_aside {
            rename_once_let_go(&removed, root)?;
        }
        return Err(error.into());
    }
    let _ = fs::remove_dir_all(&removed);
    Ok(())
}

/// Renames a folder, waiting for whoever has a file of it open: Windows refuses until then.
fn rename_once_let_go(from: &Path, to: &Path) -> io::Result<()> {
    let deadline = Instant::now() + LET_GO_WITHIN;
    loop {
        match fs::rename(from, to) {
            Err(error) if is_in_use(&error) && Instant::now() < deadline => {
                std::thread::sleep(LET_GO_RETRY);
            }
            done => return done,
        }
    }
}

/// Windows tells a file open inside the folder as a denied access, and a process working in it
/// as a sharing violation.
fn is_in_use(error: &io::Error) -> bool {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(ACCESS_DENIED | SHARING_VIOLATION)
        )
}

fn sibling(root: &Path, suffix: &str) -> PathBuf {
    let mut name = root.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{suffix}"));
    root.with_file_name(name)
}

/// The process and the moment, enough to tell apart two resets on one machine.
fn unique_suffix() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("{}-{nanos}", std::process::id())
}

fn remove_if_there(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
