# 把长文读成一条线

阅读长文时，真正消耗注意力的往往不是文字本身，而是不断被打断的视线：找不到刚才读到哪一节，图片把版面撑破，代码块与正文抢同一种语气。

行间想做的事情很简单——把页面收起来，只留下文字、图像与一条清楚的路。

## 一、先让视线有地方停

好的长文版面不需要装饰。它需要的是稳定的行宽、足够的行距，以及一条始终在场的目录。

左侧的目录只收录真正组织文章的一、二、三级标题。滚动时，当前章节会被点亮；点击任意一项，页面会把它送到视野里，而不是把读者丢回顶部。

> 阅读不是从第一行走到最后一行，而是在一座建筑里找到自己的位置。

## 二、图片应当被看见，而不是被塞进正文

图片在长文里承担的是停顿，而不是注脚。行间会把独占一段的图片交给版面：保留原始比例，限制最大高度，把放大留到需要的时候。

![图书馆里的书墙](assets/library.jpg)

这张照片来自 Unsplash。书架的颜色刚好和纸面、陶土色处在同一个温度里，所以它不需要额外的解释。

## 三、图表也可以是一段代码

图表不该逼作者离开 Markdown。把 SVG 放进围栏代码块，渲染器会验证它、保留矢量缩放，并给它一块安静的白底。

```svg
<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="560" viewBox="0 0 1200 560">
  <defs>
    <linearGradient id="paper" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#fffdf8"/>
      <stop offset="1" stop-color="#f4ede1"/>
    </linearGradient>
    <linearGradient id="bar" x1="0" y1="1" x2="0" y2="0">
      <stop offset="0" stop-color="#c76b45"/>
      <stop offset="1" stop-color="#e0a074"/>
    </linearGradient>
    <style>
      .eyebrow { font: 600 13px "SF Mono", Menlo, monospace; letter-spacing: 3px; fill: #b25330; }
      .title { font: 700 34px "Songti SC", Georgia, serif; fill: #241f19; }
      .label { font: 400 16px "PingFang SC", sans-serif; fill: #6f6659; }
      .value { font: 600 18px "SF Mono", Menlo, monospace; fill: #241f19; }
      .rule { stroke: #ded2c1; stroke-width: 1; }
    </style>
  </defs>
  <rect width="1200" height="560" fill="url(#paper)"/>
  <text x="80" y="94" class="eyebrow">READING RHYTHM / 阅读节奏</text>
  <text x="80" y="150" class="title">一天里，注意力真正可用的时间</text>
  <text x="80" y="184" class="label">把长文安排在注意力高峰，而不是塞进碎片时间。</text>
  <line x1="80" y1="420" x2="1120" y2="420" class="rule"/>
  <g>
    <rect x="130" y="330" width="72" height="90" rx="8" fill="url(#bar)" opacity=".38"/>
    <rect x="270" y="270" width="72" height="150" rx="8" fill="url(#bar)" opacity=".55"/>
    <rect x="410" y="210" width="72" height="210" rx="8" fill="url(#bar)" opacity=".72"/>
    <rect x="550" y="164" width="72" height="256" rx="8" fill="url(#bar)"/>
    <rect x="690" y="250" width="72" height="170" rx="8" fill="url(#bar)" opacity=".64"/>
    <rect x="830" y="306" width="72" height="114" rx="8" fill="url(#bar)" opacity=".44"/>
    <rect x="970" y="360" width="72" height="60" rx="8" fill="url(#bar)" opacity=".28"/>
  </g>
  <g class="value">
    <text x="138" y="474">21%</text>
    <text x="278" y="474">36%</text>
    <text x="418" y="474">52%</text>
    <text x="558" y="474">68%</text>
    <text x="698" y="474">45%</text>
    <text x="838" y="474">29%</text>
    <text x="978" y="474">15%</text>
  </g>
  <g class="label">
    <text x="130" y="512">07:00</text>
    <text x="550" y="512">10:00</text>
    <text x="970" y="512">15:00</text>
  </g>
  <text x="1120" y="512" text-anchor="end" class="label">FOLIO / MARGIN</text>
</svg>
```

图表不是装饰。它让一段关于“注意力”的论述有了可以被一眼读出的形状。

## 四、代码与表格保持自己的语气

代码块使用深色底，和纸面拉开距离；语言、复制按钮与行高都被固定在同一个节奏里。没有语言标记的代码也不会被伪装成正文。

```rust
fn main() {
    let document = std::fs::read_to_string("long-read.md")?;
    let html = markdown::render(&document);
    println!("{} bytes of quiet reading", html.len());
}
```

当内容需要横向比较时，表格比连续段落更诚实：

| 场景 | 过去 | 现在 |
| --- | --- | --- |
| 查找章节 | 反复滚动 | 左侧目录一键抵达 |
| 查看图片 | 点开新窗口 | 原位阅读，需要时放大 |
| 阅读图表 | 导出图片 | SVG 源码直接渲染 |
| 长文进度 | 无从判断 | 顶部细线与侧栏百分比 |

## 五、最后，留给阅读本身

一份文档可以很长，但阅读它的动作应该很轻。

- [x] 目录跟随滚动
- [x] 图片与 SVG 原位渲染
- [x] 深浅色主题
- [ ] 把今天想读的那一篇读完

下一份长文：[MCP Server 全面解析](../MCP.md)。

图片：Unsplash，图书馆书墙（photo-1507842217343-583bb7270b66）。
