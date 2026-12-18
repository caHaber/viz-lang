// The chart libraries compared with viz-lang. Each file is the build its
// package documents for a script tag, so the timing harness and the download
// size report load and weigh the same bytes. A short name labels a bar where
// five category labels share a phone-width chart.
export const libraries={
  vega:{name:"Vega",package:"vega",file:"build/vega.min.js",path:"/vega.js",renderer:"Canvas 2D"},
  echarts:{name:"ECharts",package:"echarts",file:"dist/echarts.min.js",path:"/echarts.js",renderer:"Canvas 2D, large mode"},
  plotly:{name:"Plotly.js",short:"Plotly",package:"plotly.js-dist-min",file:"plotly.min.js",path:"/plotly.js",renderer:"WebGL, scattergl"},
  chartjs:{name:"Chart.js",package:"chart.js",file:"dist/chart.umd.min.js",path:"/chart.js",renderer:"Canvas 2D"},
}
