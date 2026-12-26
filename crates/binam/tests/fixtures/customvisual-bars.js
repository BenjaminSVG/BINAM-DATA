// SPDX-License-Identifier: MIT
// Original Binam Data test visual using only the public host interfaces.
class Bars {
  constructor({ element, host }) {
    this.element = element;
    this.host = host;
    this.selection = host.createSelectionManager();
  }

  update({ dataViews, viewport }) {
    const data = dataViews[0];
    const category = data?.categorical?.categories[0];
    const values = data?.categorical?.values[0]?.values || [];
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", `0 0 ${Math.max(viewport.width, 180)} 150`);
    svg.style.width = "100%";
    svg.style.height = "100%";
    const scale = Math.max(1, ...values.map((value) => Math.abs(value)));
    category?.values.forEach((label, i) => {
      const row = document.createElementNS(svg.namespaceURI, "g");
      const text = document.createElementNS(svg.namespaceURI, "text");
      const bar = document.createElementNS(svg.namespaceURI, "rect");
      row.setAttribute("transform", `translate(4,${i * 25 + 5})`);
      text.setAttribute("y", "14");
      text.textContent = String(label);
      bar.setAttribute("x", "92");
      bar.setAttribute("height", "17");
      bar.setAttribute("width", String(Math.max(2, Math.abs(values[i]) / scale * 100)));
      bar.setAttribute("fill", data.metadata.objects.bars?.fill?.solid?.color || this.host.colorPalette.getColor(label).value);
      bar.onclick = () => this.selection.select(this.host.createSelectionIdBuilder().withCategory(category, i).createSelectionId());
      bar.onpointerenter = () => this.host.tooltipService.show({ coordinates: [10, 10], dataItems: [{ displayName: label, value: String(values[i]) }] });
      bar.onpointerleave = () => this.host.tooltipService.hide();
      row.append(text, bar);
      svg.append(row);
    });
    svg.dataset.eval = String(new Function("return 42")());
    this.element.replaceChildren(svg);
  }

  getFormattingModel() {
    this.element.dataset.format = "consultado";
    return { cards: [] };
  }
}
powerbi.visuals.plugins.BinamDataPruebaBarras = { create: (options) => new Bars(options) };
