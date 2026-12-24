"""Writes a small skin of its own for the lab: the windows a player moves
things in, with the names the client binds. Plain boxes, no pictures."""
import pathlib
import sys

FOLDER = pathlib.Path(sys.argv[1]) / "uifiles" / "default"
FOLDER.mkdir(parents=True, exist_ok=True)


def place(x, y, w, h):
    return (f"<Location><X>{x}</X><Y>{y}</Y></Location>"
            f"<Size><CX>{w}</CX><CY>{h}</CY></Size>")


class Window:
    def __init__(self, screen, title, x, y, w, h):
        self.screen, self.title, self.at = screen, title, place(x, y, w, h)
        self.items, self.pieces = [], []

    def add(self, tag, name, box, inside="", screen_id=True):
        said = f"<ScreenID>{name}</ScreenID>" if screen_id else ""
        self.items.append(f'<{tag} item="{name}">{said}{place(*box)}{inside}</{tag}>')
        self.pieces.append(name)

    def button(self, name, text, *box):
        self.add("Button", name, box, f"<Text>{text}</Text>")

    def label(self, name, *box):
        self.add("Label", name, box, "<Text>-</Text>")

    def slot(self, number, *box):
        self.add("InvSlot", f"{self.screen}Slot{number}", box, f"<EQType>{number}</EQType>")

    def text(self):
        pieces = "".join(f"<Pieces>{piece}</Pieces>" for piece in self.pieces)
        return ("<XML>\n" + "\n".join(self.items)
                + f'\n<Screen item="{self.screen}">{self.at}<Text>{self.title}</Text>'
                + "<Style_Titlebar>true</Style_Titlebar><Style_Closebox>true</Style_Closebox>"
                + "<Style_Border>true</Style_Border>" + pieces + "</Screen>\n</XML>\n")

    def save(self, file):
        (FOLDER / file).write_text(self.text())


for name in ["EQUI_Animations.xml", "EQUI_Templates.xml"]:
    (FOLDER / name).write_text("<XML/>\n")

CELL = 34


def grid(window, numbers, x, y, across):
    for at, number in enumerate(numbers):
        window.slot(number, x + at % across * CELL, y + at // across * CELL, CELL - 2, CELL - 2)


def money(window, name, x, y):
    for at in range(4):
        window.button(f"{name}{at}", "0", x + at * 62, y, 58, 20)


bag = Window("InventoryWindow", "Inventory", 10, 40, 330, 330)
grid(bag, range(0, 22), 8, 8, 8)
grid(bag, range(22, 30), 8, 118, 8)
money(bag, "IW_Money", 8, 160)
bag.button("IW_Destroy", "Destroy", 8, 190, 80, 22)
bag.button("IW_Skills", "Skills", 92, 190, 80, 22)
bag.save("EQUI_Inventory.xml")

bank = Window("BankWnd", "Bank", 350, 40, 300, 170)
bank.label("BW_BankerName", 8, 4, 200, 16)
grid(bank, range(2000, 2008), 8, 24, 8)
money(bank, "BW_Money", 8, 70)
bank.button("BW_ChangeButton", "Change", 8, 100, 80, 22)
bank.button("DoneButton", "Done", 92, 100, 80, 22)
bank.save("EQUI_BankWnd.xml")

pack = Window("ContainerWindow", "Container", 660, 40, 90, 260)
pack.label("Container_Label", 4, 2, 80, 14)
grid(pack, range(30, 40), 6, 20, 2)
pack.button("Container_Combine", "Combine", 6, 196, 70, 20)
pack.button("DoneButton", "Done", 6, 218, 70, 20)
pack.save("EQUI_Container.xml")

give = Window("GiveWnd", "Give", 350, 220, 260, 150)
give.label("GVW_NPCName", 8, 4, 200, 16)
grid(give, range(3000, 3004), 8, 24, 4)
money(give, "GVW_MyMoney", 8, 64)
give.button("GVW_Give_Button", "Give", 8, 92, 80, 22)
give.button("GVW_Cancel_Button", "Cancel", 92, 92, 80, 22)
give.save("EQUI_GiveWnd.xml")

trade = Window("TradeWnd", "Trade", 350, 220, 300, 260)
trade.label("TRDW_HisName", 8, 4, 120, 16)
trade.label("TRDW_MyName", 150, 4, 120, 16)
grid(trade, range(3008, 3016), 8, 24, 4)
grid(trade, range(3000, 3008), 150, 24, 4)
money(trade, "TRDW_HisMoney", 8, 100)
money(trade, "TRDW_MyMoney", 8, 126)
trade.button("TRDW_Trade_Button", "Trade", 8, 154, 80, 22)
trade.button("TRDW_Cancel_Button", "Cancel", 92, 154, 80, 22)
trade.save("EQUI_TradeWnd.xml")

loot = Window("LootWnd", "Loot", 350, 380, 300, 240)
loot.label("LW_CorpseName", 8, 4, 200, 16)
grid(loot, range(5000, 5032), 8, 24, 8)
loot.button("DoneButton", "Done", 8, 168, 80, 22)
loot.save("EQUI_LootWnd.xml")

shop = Window("MerchantWnd", "Merchant", 660, 310, 380, 330)
shop.label("MW_MerchantName", 8, 4, 200, 16)
grid(shop, range(6000, 6050), 8, 24, 10)
shop.label("MW_SelectedItemLabel", 8, 200, 200, 16)
shop.label("MW_SelectedPriceLabel", 8, 218, 200, 16)
shop.button("MW_SelectedItem", "", 230, 200, 40, 40)
shop.button("MW_Buy_Button", "Buy", 8, 244, 80, 22)
shop.button("MW_Sell_Button", "Sell", 92, 244, 80, 22)
shop.button("MW_Done_Button", "Done", 176, 244, 80, 22)
shop.save("EQUI_MerchantWnd.xml")

many = Window("QuantityWnd", "Quantity", 400, 300, 220, 110)
many.add("Slider", "QTYW_Slider", (8, 8, 200, 16))
many.add("Editbox", "QTYW_SliderInput", (8, 30, 100, 20))
many.button("QTYW_Accept_Button", "Accept", 8, 56, 80, 22)
many.save("EQUI_QuantityWnd.xml")

book = Window("SpellBookWnd", "Spellbook", 200, 200, 460, 330)
for at in range(16):
    x, y = 12 + at % 8 * 52, 16 + at // 8 * 90
    book.button(f"SBW_Spell{at}", "", x, y, 40, 40)
    book.label(f"SBW_SpellName{at}", x, y + 42, 50, 30)
book.label("SBW_LeftPageNum", 12, 200, 40, 16)
book.label("SBW_RightPageNum", 380, 200, 40, 16)
book.button("SBW_PageDown_Button", "Back", 12, 220, 60, 22)
book.button("SBW_PageUp_Button", "On", 380, 220, 60, 22)
book.button("DoneButton", "Done", 200, 220, 60, 22)
book.save("EQUI_SpellBookWnd.xml")

ask = Window("ConfirmationDialogBox", "Confirm", 500, 300, 300, 120)
ask.add("STMLbox", "CD_TextOutput", (10, 10, 280, 60))
ask.button("Yes_Button", "Yes", 20, 80, 80, 24)
ask.button("No_Button", "No", 200, 80, 80, 24)
ask.button("OK_Button", "OK", 110, 80, 80, 24)
ask.save("EQUI_ConfirmationDialog.xml")
