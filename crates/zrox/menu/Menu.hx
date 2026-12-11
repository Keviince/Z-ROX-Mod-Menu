// The Z-ROX menu movie: draws a `zrox::menu::View` in the style of the game's own menus. Z-ROX
// calls `root.zrox_set(...)` whenever the view changes and `root.zrox_hide()` when the menu
// closes; the game draws the movie every frame by itself.
//
// Build: ./build.sh (needs Haxe 4); the output is committed as menu.swf. Preview with sample data:
// ./build.sh -D zrox_preview_main (or _spawn), then open menu.swf in any SWF player.

import flash.display.Loader;
import flash.display.Shape;
import flash.display.Sprite;
import flash.text.Font;
import flash.text.TextField;
import flash.text.TextFieldAutoSize;
import flash.text.TextFormat;
import flash.text.TextFormatAlign;
import flash.events.Event;
import flash.net.URLRequest;

// 字符范围由 sync_cn_font.py 自动扫描并更新，请勿手动修改。
@:font("NotoSansSC-Regular.ttf", "\u0020-\u007E\u00A0-\u00FF\u2014\u2018-\u2019\u201C-\u201D\u2026\u203A\u3001-\u3002\u300A-\u300B\u4E00\u4E09-\u4E0B\u4E0D-\u4E0E\u4E14\u4E16\u4E1A\u4E2A\u4E2D\u4E3A-\u4E3B\u4E3E\u4E45\u4E4B\u4E58\u4E5F\u4E88-\u4E89\u4E8E\u4E9A\u4EA1\u4EAE\u4EB2\u4EBA\u4EC7\u4ECE\u4ED3\u4ED6\u4EE5\u4EEA\u4EF6\u4EFB\u4F0F\u4F1A\u4F20\u4F24\u4F4D\u4F4F\u4F53\u4F55\u4F5C\u4F60\u4F69\u4F7F\u4F9D\u4FDD\u4FEE\u500D\u5012\u503C\u503E\u505C\u5065\u508D\u5141\u5148-\u5149\u514D\u5165\u5168\u516C\u5171\u5173\u5176-\u5177\u5185\u518D\u519B\u51B2\u51BB\u51C0\u51CF\u51D1\u51E0\u51EF\u51FA-\u51FB\u5206-\u5207\u5217\u5219\u5224\u5229\u5230\u5236-\u5237\u523A\u524D\u5267\u529B\u529F-\u52A1\u52A8\u52B2\u52BF\u5305\u5316\u5319\u5339-\u533A\u5347-\u5348\u5355\u5357\u5361\u536B\u5373\u5378\u539F\u53BF\u53CB\u53CD\u53D1\u53D6-\u53D8\u53E4\u53EF-\u53F0\u5404\u540D-\u540E\u5411\u542C\u542F\u5438\u5458\u5468\u547C-\u547D\u548C\u55B7\u5609\u5668\u56DE\u56F4\u56FD-\u56FE\u5728\u5730\u573A\u574F-\u5750\u5760\u578B\u57A2\u57CE\u57DF\u57FA\u5821\u5899\u589E\u58F0\u5904\u5907\u590D\u5916\u591C\u5927\u5929\u5931\u5934\u5954\u5957\u597D\u5982\u59CB\u5A03\u5A05\u5B50\u5B58\u5B89\u5B8C\u5B9A\u5B9D-\u5B9E\u5BB3\u5BB6\u5BC6\u5BD3\u5BF9\u5BFC\u5C04\u5C06\u5C0F\u5C11\u5C14\u5C1A\u5C3C-\u5C3D\u5C40\u5C42\u5C4B\u5C4F\u5C5E\u5C71\u5C9B\u5CB8\u5CF0\u5DDE\u5DF2\u5DF4\u5E02-\u5E03\u5E0C\u5E26\u5E2E\u5E38\u5E45\u5E55\u5E73\u5E76\u5E93-\u5E94\u5E97\u5EA6\u5EFA\u5F00\u5F0F\u5F15\u5F39-\u5F3A\u5F53\u5F55\u5F62\u5F84-\u5F85\u5F92\u5FAA\u5FC3\u5FC5\u5FEB\u6001\u6027\u603B\u604B\u6062\u6068-\u6069\u6076\u60AC\u60C5\u610F\u611F\u6162\u620F-\u6212\u6216\u6218\u6234\u623F-\u6240\u624B\u6263\u626E\u6276\u628A\u629A\u62A4-\u62A5\u62C9\u62E9\u62FE\u6301\u6309\u635F\u6362\u6377\u6389\u63A5\u63A7-\u63A8\u63D0\u641C\u643A\u6446\u6454\u649E\u64AD\u64CE\u6536\u6539\u653E\u6548\u654C\u6570\u6574\u6587\u65AF-\u65B0\u65B9\u65BD\u65C5\u65E0\u65E9\u65F6\u6602\u661F\u663E\u6643\u665A\u6668\u666F\u66B4\u66FC\u6700\u6709\u670D\u672A\u672C\u672F\u673A\u6740\u6765\u6770\u6781\u679C\u67AA\u67E5\u6807\u683C\u68B0\u68C0\u68EE\u69B4\u69FD\u6A21\u6B21\u6B62-\u6B66\u6B7B\u6BCF\u6C14\u6C27\u6C2E\u6C34\u6C38\u6C42\u6C57\u6C61\u6C7D\u6C83\u6C99\u6CA1\u6CB9\u6CBF\u6CD5\u6CF0\u6CF3\u6D01\u6D17\u6D3B\u6D3E\u6D6E\u6D77\u6DE1\u6DF1\u6DFB\u6E05\u6E0D\u6E29\u6E2F\u6E38\u6E7E\u6E90\u6EE1\u6EE4\u6EE8-\u6EE9\u6F02\u6F06\u6F14\u6F5C\u6FD2\u706B\u706D\u707C\u70B8-\u70B9\u70BD\u70E7\u70ED\u7130\u7136\u7184\u71C3\u7206\u7248\u7269\u7275\u72AF\u72B6\u72C2\u72D9\u72F1\u7387\u73AF-\u73B0\u73E0\u7406\u74E6\u751F\u7528\u7531-\u7532\u7535\u753B\u754C\u7559\u75AB\u75AF\u7684\u76D1\u76D6\u76EE\u76F4\u770B\u77AC\u77ED\u7801\u7814\u786E\u788D\u78B0\u793A\u795E\u7981\u798F\u79BB\u79D1-\u79D2\u79D8\u79DF\u79F0\u79FB\u7A76\u7A7A\u7A7F\u7A81\u7A97\u7AA5\u7ACB\u7AD9\u7B14\u7B2C\u7B49\u7B51-\u7B52\u7BA1\u7BAD\u7BB1\u7C73\u7CBE\u7CFB\u7D22\u7D27\u7EA7\u7EBF\u7EC4\u7EC8\u7ECF\u7ED3\u7ED9\u7EDF\u7EED\u7EF4\u7F09\u7F57\u7F6A\u7F6E\u7FFB\u8005\u8017\u804C\u8089\u808C\u80CE\u80FD\u811A\u8131\u819C\u81EA\u81F3-\u81F4\u8272\u82E5\u82F1\u836F\u83B1\u83B7\u83DC\u83F2\u843D\u8457\u8840\u884C\u8857\u8863\u8868\u886B-\u886C\u88AB\u88C5\u88E4\u897F\u8986\u89C1-\u89C2\u89C6\u89C9\u89D2\u89E3\u89E6\u8B66\u8BA4\u8BB0\u8BB8\u8BBE\u8BD5\u8BE5\u8BF7\u8C61\u8D25\u8D34\u8D4B-\u8D4C\u8D70\u8D77\u8DC3\u8DD1\u8DDD\u8DDF\u8DE8\u8DEF\u8DF3\u8E72\u8EAB\u8F66\u8F6E\u8F7B\u8F7D\u8F86\u8F93\u8FB9\u8FBE\u8FC7\u8FD0-\u8FD1\u8FD8\u8FDB-\u8FDC\u8FEA\u8FF7\u8FF9\u9001\u9009\u9010\u901A\u901F\u9063\u90E8\u90FD\u914D\u9152\u91CD-\u91CF\u91D1\u94A5\u94B1\u94F6\u94FA\u9501\u950B\u952E\u9547\u955C\u95E8\u95EA\u95ED\u95F4\u961F\u9632\u9644-\u9645\u964D\u9650\u9664\u9669\u968F-\u9690\u969C\u96F6\u96FE\u9700\u9707\u970D\u9730\u9732\u9759\u9760\u9762\u97F3\u9876\u9879\u9884\u989D\u98CE\u98DE\u9970\u9986\u9A76\u9A91\u9AD8\u9ED1\u9ED8\uFF01\uFF08-\uFF09\uFF0C\uFF1A-\uFF1B\uFF1F")
class MenuFont extends Font {}

@:font("NotoSansSC-Bold.ttf", "\u0020-\u007E\u00A0-\u00FF\u2014\u2018-\u2019\u201C-\u201D\u2026\u203A\u3001-\u3002\u300A-\u300B\u4E00\u4E09-\u4E0B\u4E0D-\u4E0E\u4E14\u4E16\u4E1A\u4E2A\u4E2D\u4E3A-\u4E3B\u4E3E\u4E45\u4E4B\u4E58\u4E5F\u4E88-\u4E89\u4E8E\u4E9A\u4EA1\u4EAE\u4EB2\u4EBA\u4EC7\u4ECE\u4ED3\u4ED6\u4EE5\u4EEA\u4EF6\u4EFB\u4F0F\u4F1A\u4F20\u4F24\u4F4D\u4F4F\u4F53\u4F55\u4F5C\u4F60\u4F69\u4F7F\u4F9D\u4FDD\u4FEE\u500D\u5012\u503C\u503E\u505C\u5065\u508D\u5141\u5148-\u5149\u514D\u5165\u5168\u516C\u5171\u5173\u5176-\u5177\u5185\u518D\u519B\u51B2\u51BB\u51C0\u51CF\u51D1\u51E0\u51EF\u51FA-\u51FB\u5206-\u5207\u5217\u5219\u5224\u5229\u5230\u5236-\u5237\u523A\u524D\u5267\u529B\u529F-\u52A1\u52A8\u52B2\u52BF\u5305\u5316\u5319\u5339-\u533A\u5347-\u5348\u5355\u5357\u5361\u536B\u5373\u5378\u539F\u53BF\u53CB\u53CD\u53D1\u53D6-\u53D8\u53E4\u53EF-\u53F0\u5404\u540D-\u540E\u5411\u542C\u542F\u5438\u5458\u5468\u547C-\u547D\u548C\u55B7\u5609\u5668\u56DE\u56F4\u56FD-\u56FE\u5728\u5730\u573A\u574F-\u5750\u5760\u578B\u57A2\u57CE\u57DF\u57FA\u5821\u5899\u589E\u58F0\u5904\u5907\u590D\u5916\u591C\u5927\u5929\u5931\u5934\u5954\u5957\u597D\u5982\u59CB\u5A03\u5A05\u5B50\u5B58\u5B89\u5B8C\u5B9A\u5B9D-\u5B9E\u5BB3\u5BB6\u5BC6\u5BD3\u5BF9\u5BFC\u5C04\u5C06\u5C0F\u5C11\u5C14\u5C1A\u5C3C-\u5C3D\u5C40\u5C42\u5C4B\u5C4F\u5C5E\u5C71\u5C9B\u5CB8\u5CF0\u5DDE\u5DF2\u5DF4\u5E02-\u5E03\u5E0C\u5E26\u5E2E\u5E38\u5E45\u5E55\u5E73\u5E76\u5E93-\u5E94\u5E97\u5EA6\u5EFA\u5F00\u5F0F\u5F15\u5F39-\u5F3A\u5F53\u5F55\u5F62\u5F84-\u5F85\u5F92\u5FAA\u5FC3\u5FC5\u5FEB\u6001\u6027\u603B\u604B\u6062\u6068-\u6069\u6076\u60AC\u60C5\u610F\u611F\u6162\u620F-\u6212\u6216\u6218\u6234\u623F-\u6240\u624B\u6263\u626E\u6276\u628A\u629A\u62A4-\u62A5\u62C9\u62E9\u62FE\u6301\u6309\u635F\u6362\u6377\u6389\u63A5\u63A7-\u63A8\u63D0\u641C\u643A\u6446\u6454\u649E\u64AD\u64CE\u6536\u6539\u653E\u6548\u654C\u6570\u6574\u6587\u65AF-\u65B0\u65B9\u65BD\u65C5\u65E0\u65E9\u65F6\u6602\u661F\u663E\u6643\u665A\u6668\u666F\u66B4\u66FC\u6700\u6709\u670D\u672A\u672C\u672F\u673A\u6740\u6765\u6770\u6781\u679C\u67AA\u67E5\u6807\u683C\u68B0\u68C0\u68EE\u69B4\u69FD\u6A21\u6B21\u6B62-\u6B66\u6B7B\u6BCF\u6C14\u6C27\u6C2E\u6C34\u6C38\u6C42\u6C57\u6C61\u6C7D\u6C83\u6C99\u6CA1\u6CB9\u6CBF\u6CD5\u6CF0\u6CF3\u6D01\u6D17\u6D3B\u6D3E\u6D6E\u6D77\u6DE1\u6DF1\u6DFB\u6E05\u6E0D\u6E29\u6E2F\u6E38\u6E7E\u6E90\u6EE1\u6EE4\u6EE8-\u6EE9\u6F02\u6F06\u6F14\u6F5C\u6FD2\u706B\u706D\u707C\u70B8-\u70B9\u70BD\u70E7\u70ED\u7130\u7136\u7184\u71C3\u7206\u7248\u7269\u7275\u72AF\u72B6\u72C2\u72D9\u72F1\u7387\u73AF-\u73B0\u73E0\u7406\u74E6\u751F\u7528\u7531-\u7532\u7535\u753B\u754C\u7559\u75AB\u75AF\u7684\u76D1\u76D6\u76EE\u76F4\u770B\u77AC\u77ED\u7801\u7814\u786E\u788D\u78B0\u793A\u795E\u7981\u798F\u79BB\u79D1-\u79D2\u79D8\u79DF\u79F0\u79FB\u7A76\u7A7A\u7A7F\u7A81\u7A97\u7AA5\u7ACB\u7AD9\u7B14\u7B2C\u7B49\u7B51-\u7B52\u7BA1\u7BAD\u7BB1\u7C73\u7CBE\u7CFB\u7D22\u7D27\u7EA7\u7EBF\u7EC4\u7EC8\u7ECF\u7ED3\u7ED9\u7EDF\u7EED\u7EF4\u7F09\u7F57\u7F6A\u7F6E\u7FFB\u8005\u8017\u804C\u8089\u808C\u80CE\u80FD\u811A\u8131\u819C\u81EA\u81F3-\u81F4\u8272\u82E5\u82F1\u836F\u83B1\u83B7\u83DC\u83F2\u843D\u8457\u8840\u884C\u8857\u8863\u8868\u886B-\u886C\u88AB\u88C5\u88E4\u897F\u8986\u89C1-\u89C2\u89C6\u89C9\u89D2\u89E3\u89E6\u8B66\u8BA4\u8BB0\u8BB8\u8BBE\u8BD5\u8BE5\u8BF7\u8C61\u8D25\u8D34\u8D4B-\u8D4C\u8D70\u8D77\u8DC3\u8DD1\u8DDD\u8DDF\u8DE8\u8DEF\u8DF3\u8E72\u8EAB\u8F66\u8F6E\u8F7B\u8F7D\u8F86\u8F93\u8FB9\u8FBE\u8FC7\u8FD0-\u8FD1\u8FD8\u8FDB-\u8FDC\u8FEA\u8FF7\u8FF9\u9001\u9009\u9010\u901A\u901F\u9063\u90E8\u90FD\u914D\u9152\u91CD-\u91CF\u91D1\u94A5\u94B1\u94F6\u94FA\u9501\u950B\u952E\u9547\u955C\u95E8\u95EA\u95ED\u95F4\u961F\u9632\u9644-\u9645\u964D\u9650\u9664\u9669\u968F-\u9690\u969C\u96F6\u96FE\u9700\u9707\u970D\u9730\u9732\u9759\u9760\u9762\u97F3\u9876\u9879\u9884\u989D\u98CE\u98DE\u9970\u9986\u9A76\u9A91\u9AD8\u9ED1\u9ED8\uFF01\uFF08-\uFF09\uFF0C\uFF1A-\uFF1B\uFF1F")
class MenuFontBold extends Font {}

class MenuView extends Sprite {
	// Z-ROX: a clean mod menu. Stage pixels (the stage is 1920x1080).
	static inline var X = 72.0;
	static inline var Y = 72.0;
	static inline var W = 460.0;
	static inline var BANNER_H = 96.0;
	static inline var ACCENT_H = 4.0;
	static inline var SUB_H = 36.0;
	static inline var ROW_H = 36.0;
	static inline var FOOT_H = 26.0;
	static inline var PAD = 14.0;
	static inline var MAX_ROWS = 10;
	/** The whole menu is drawn at this size, growing from its top-left corner. */
	public static inline var SCALE = 1.5;

	static inline var NAME = "Z-ROX";
	static inline var BANNER_TOP = 0x161616;
	static inline var BANNER_BOTTOM = 0x050505;
	static inline var ACCENT = 0x2FD46B;
	static inline var ACCENT_DARK = 0x13803A;
	static inline var PANEL = 0x000000;
	static inline var PANEL_ALPHA = 0.82;
	static inline var HIGHLIGHT = 0xF2F2F2;
	static inline var TEXT = 0xF2F2F2;
	static inline var TEXT_DIM = 0x9A9A9A;
	static inline var TEXT_DARK = 0x0C0C0C;

	var bg:Shape;
	var title:TextField;
	var tag:TextField;
	var sub:TextField;
	var counter:TextField;
	var labels:Array<TextField> = [];
	var details:Array<TextField> = [];
	var footer:TextField;
	var description:TextField;
	var regular:String;
	var bold:String;

	public function new() {
		super();
		Font.registerFont(MenuFont);
		Font.registerFont(MenuFontBold);
		regular = new MenuFont().fontName;
		bold = new MenuFontBold().fontName;
		bg = new Shape();
		addChild(bg);
		title = text(bold, 46, TEXT, TextFormatAlign.CENTER);
		tag = text(regular, 12, ACCENT, TextFormatAlign.CENTER);
		sub = text(bold, 16, ACCENT, TextFormatAlign.LEFT);
		counter = text(regular, 16, TEXT_DIM, TextFormatAlign.RIGHT);
		for (i in 0...MAX_ROWS) {
			labels.push(text(regular, 19, TEXT, TextFormatAlign.LEFT));
			details.push(text(bold, 16, TEXT, TextFormatAlign.RIGHT));
		}
		footer = text(regular, 13, TEXT_DIM, TextFormatAlign.CENTER);
		description = text(regular, 16, TEXT, TextFormatAlign.LEFT);
		description.wordWrap = true;
		description.multiline = true;
		scaleX = scaleY = SCALE;
		x = X * (1 - SCALE);
		y = Y * (1 - SCALE);
		visible = false;
	}

	function text(font:String, size:Int, color:Int, align:TextFormatAlign):TextField {
		var t = new TextField();
		t.embedFonts = true;
		t.selectable = false;
		t.defaultTextFormat = new TextFormat(font, size, color, null, null, null, null, null, align);
		addChild(t);
		return t;
	}

	function place(t:TextField, x:Float, y:Float, w:Float, h:Float, s:String, ?color:Int) {
		t.x = x;
		t.y = y;
		t.width = w;
		t.height = h;
		t.text = s;
		if (color != null) t.textColor = color;
	}

	function rect(x:Float, y:Float, w:Float, h:Float, color:Int, alpha:Float) {
		bg.graphics.beginFill(color, alpha);
		bg.graphics.drawRect(x, y, w, h);
		bg.graphics.endFill();
	}

	function vgradient(x:Float, y:Float, w:Float, h:Float, top:Int, bottom:Int) {
		var m = new flash.geom.Matrix();
		m.createGradientBox(w, h, Math.PI / 2, x, y);
		bg.graphics.beginGradientFill(flash.display.GradientType.LINEAR, [top, bottom], [1.0, 1.0], [0, 255], m);
		bg.graphics.drawRect(x, y, w, h);
		bg.graphics.endFill();
	}

	/**
	 * Shows the menu.
	 * - `rows`: one row per line; each line is `kind \t label \t detail`, kind being `a` (action),
	 *   `s` (submenu), `0` / `1` (toggle off / on).
	 * - `highlighted`: index into `rows`, or -1.
	 * - `search`: the search text, or null for a page without a search field.
	 */
	@:keep public function zrox_set(titleText:String, search:String, counterText:String, rows:String, highlighted:Int,
			descriptionText:String):Bool {
		bg.graphics.clear();
		var y = Y;

		// Banner: the menu's name on a dark gradient, a thin accent line under it.
		vgradient(X, y, W, BANNER_H, BANNER_TOP, BANNER_BOTTOM);
		rect(X, y, 4, BANNER_H, ACCENT, 1.0);
		place(title, X, y + 14, W, 60, NAME);
		place(tag, X, y + BANNER_H - 24, W, 20, "中文修改器");
		y += BANNER_H;
		rect(X, y, W, ACCENT_H, ACCENT, 1.0);
		y += ACCENT_H;

		// Page bar: the page's name (or the search), the position on the right.
		rect(X, y, W, SUB_H, PANEL, 0.95);
		var page = titleText == null || titleText == "" || titleText == "Z-ROX" ? "主菜单" : titleText.toUpperCase();
		var subText = search == null ? page : "搜索: " + search.toUpperCase() + "_";
		place(sub, X + PAD, y + 8, W - 2 * PAD - 90, SUB_H, subText);
		place(counter, X + W - PAD - 90, y + 8, 90, SUB_H, counterText);
		y += SUB_H;
		rect(X, y, W, 1, 0x2A2A2A, 1.0);
		y += 1;

		var lines = rows == null || rows == "" ? [] : rows.split("\n");
		for (i in 0...MAX_ROWS) {
			var on = i < lines.length;
			labels[i].visible = on;
			details[i].visible = on;
			if (!on) continue;
			var f = lines[i].split("\t");
			var kind = f[0];
			var hi = i == highlighted;
			var color = hi ? TEXT_DARK : TEXT;
			if (hi) {
				rect(X, y, W, ROW_H, HIGHLIGHT, 1.0);
				rect(X, y, 4, ROW_H, ACCENT, 1.0);
			} else {
				rect(X, y, W, ROW_H, PANEL, PANEL_ALPHA);
			}
			var right = "";
			var rightColor = color;
			switch (kind) {
				case "s":
					right = "›";
				case "1":
					right = "开";
					rightColor = hi ? ACCENT_DARK : ACCENT;
				case "0":
					right = "关";
					rightColor = hi ? 0x666666 : TEXT_DIM;
				default:
					right = f.length > 2 ? f[2] : "";
					if (!hi) rightColor = TEXT_DIM;
			}
			place(labels[i], X + PAD + 2, y + 6, W - 2 * PAD - 150, ROW_H, f.length > 1 ? f[1] : "", color);
			place(details[i], X + W - PAD - 190, y + 8, 190, ROW_H, right, rightColor);
			y += ROW_H;
		}
		if (lines.length == 0) {
			rect(X, y, W, ROW_H, PANEL, PANEL_ALPHA);
			labels[0].visible = true;
			place(labels[0], X + PAD + 2, y + 6, W - 2 * PAD, ROW_H, "无匹配项", TEXT_DIM);
			y += ROW_H;
		}

		// Footer: a slim bar that closes the list.
		rect(X, y, W, 1, 0x2A2A2A, 1.0);
		y += 1;
		rect(X, y, W, FOOT_H, PANEL, 0.95);
		place(footer, X, y + 4, W, FOOT_H, "Z-ROX  ·  " + (counterText == null ? "" : counterText));
		y += FOOT_H;

		var hasDescription = descriptionText != null && descriptionText != "";
		description.visible = hasDescription;
		if (hasDescription) {
			y += 6;
			rect(X, y, W, 3, ACCENT, 1.0);
			place(description, X + PAD, y + 10, W - 2 * PAD, 60, descriptionText);
			description.autoSize = TextFieldAutoSize.LEFT;
			rect(X, y + 3, W, description.height + 16, PANEL, PANEL_ALPHA);
		}
		visible = true;
		return true;
	}

	@:keep public function zrox_hide():Bool {
		visible = false;
		return true;
	}
}

/**
 * Images a mod shows on screen (game textures, by `img://<dictionary key>/<texture hash>`), on a
 * layer under the menu. Z-ROX calls `root.zrox_images(spec)` with the whole set whenever it
 * changes: one image per line, `url \t x \t y \t width \t height` in stage pixels (1920x1080).
 */
class ImageLayer extends Sprite {
	var shown:Map<String, Loader> = new Map();

	public function new() {
		super();
	}

	@:keep public function zrox_images(spec:String):Bool {
		var keep = new Map<String, Bool>();
		var lines = spec == null || spec == "" ? [] : spec.split("\n");
		for (line in lines) {
			var f = line.split("\t");
			if (f.length < 5) continue;
			var key = line;
			keep.set(key, true);
			if (shown.exists(key)) continue;
			var l = new Loader();
			l.x = Std.parseFloat(f[1]);
			l.y = Std.parseFloat(f[2]);
			var w = Std.parseFloat(f[3]), h = Std.parseFloat(f[4]);
			l.contentLoaderInfo.addEventListener(Event.COMPLETE, function(_) {
				l.width = w;
				l.height = h;
			});
			l.load(new URLRequest(f[0]));
			addChild(l);
			shown.set(key, l);
		}
		for (key in [for (k in shown.keys()) k]) {
			if (!keep.exists(key)) {
				var l = shown.get(key);
				removeChild(l);
				l.unload();
				shown.remove(key);
			}
		}
		return true;
	}
}

/** Entry point: the movie's root is Haxe's boot clip, so the menu is added to it. */
class Menu {
	static function main() {
		// The movie's root is Haxe's boot clip: put the menu on it and publish the two entry points
		// there, as `root.zrox_set` / `root.zrox_hide` (fields MenuBuild adds to it).
		var m = new MenuView();
		var images = new ImageLayer();
		var root:Dynamic = flash.Lib.current;
		root.addChild(images);
		root.addChild(m);
		root.zrox_images = images.zrox_images;
		root.zrox_set = m.zrox_set;
		root.zrox_hide = m.zrox_hide;
		#if zrox_preview_images
		images.zrox_images("https://example.org/x.png\t100\t100\t256\t256");
		#end
		#if zrox_preview_main
		m.zrox_set("Z-ROX", null, "1/2", "s\tSpawn vehicle\t\n1\tInvincible\t", 0, "Pick a vehicle to spawn next to you.");
		#elseif zrox_preview_spawn
		m.zrox_set("Spawn vehicle", "ban", "2/4",
			"a\tBanshee\tBravado\na\tBanshee 900R\tBravado\na\tBanshee GTS\tBravado\na\tBandito\tBF", 1, "");
		#end
	}
}
