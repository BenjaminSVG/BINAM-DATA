main <- function() {
    size <- as.integer(commandArgs(trailingOnly = TRUE))
    scope <- new.env(hash = FALSE, parent = globalenv())
    load_inputs(scope)
    if (ncol(scope$dataset) == 0L) {
        scope$dataset <- head(scope$dataset, 1L)
    } else {
        scope$dataset <- unique(scope$dataset)
    }
    output <- file.path(getwd(), "visual.png")
    device <- function() {
        if (.Platform$OS.type == "windows") {
            grDevices::png(output, width = size[1L], height = size[2L], res = size[3L])
        } else {
            grDevices::png(output, width = size[1L], height = size[2L], res = size[3L],
                           type = "cairo")
        }
    }
    options(device = device)
    device()
    target <- grDevices::dev.cur()
    grDevices::dev.control("enable")
    drawn <- TRUE
    on.exit({
        if (target %in% grDevices::dev.list()) grDevices::dev.off(target)
        # A blank page is not an image: drop the file so the caller reports that nothing was drawn.
        if (!drawn) unlink(output)
    })
    for (expr in parse("user-script.txt", encoding = "UTF-8")) {
        value <- withVisible(eval(expr, envir = scope))
        if (value$visible) print(value$value)
    }
    drawn <- tryCatch({
        if (target %in% grDevices::dev.list()) {
            grDevices::dev.set(target)
            length(grDevices::recordPlot()[[1L]]) > 0L
        } else TRUE
    }, error = function(e) TRUE)
}
main()
