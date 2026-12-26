main <- function() {
    signature <- "Binam-script-1"
    encode_text <- function(value) {
        paste0("s", paste(format(charToRaw(enc2utf8(value))), collapse = ""))
    }
    encode <- function(value) {
        if (length(value) != 1L || is.list(value)) stop("Unsupported cell type")
        if (is.na(value)) return("s")
        encode_text(as.character(value))
    }

    scope <- new.env(parent = globalenv())
    load_inputs(scope)
    output_path <- file.path(getwd(), "output.tsv")
    for (expr in parse("user-script.txt", encoding = "UTF-8")) eval(expr, envir = scope)

    output <- file(output_path, open = "wb")
    on.exit(close(output), add = TRUE)
    remaining_bytes <- 50 * 1024 * 1024
    remaining_items <- 1000000
    write_line <- function(text) {
        remaining_bytes <<- remaining_bytes - nchar(text, type = "bytes") - 1L
        if (remaining_bytes < 0) stop("Binam Data output exceeded 50 MiB")
        writeLines(text, output, useBytes = TRUE)
    }
    row <- function(cells) write_line(paste(c("v", cells), collapse = "\t"))
    write_line(signature)
    for (name in ls(scope, all.names = TRUE, sorted = FALSE)) {
        frame <- get(name, envir = scope, inherits = FALSE)
        if (!is.data.frame(frame)) next
        if (any(vapply(frame, function(column) !is.null(dim(column)), logical(1)))) {
            stop("Unsupported array column")
        }
        remaining_items <- remaining_items - (1 + nrow(frame)) * (1 + ncol(frame))
        if (remaining_items < 0) stop("Binam Data output exceeded one million cells and structural items")
        row(c(encode_text(name), as.character(nrow(frame))))
        row(vapply(names(frame), encode_text, character(1)))
        for (i in seq_len(nrow(frame))) {
            row(vapply(frame, function(column) encode(column[i]), character(1)))
        }
    }
}
main()
