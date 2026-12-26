"""Rebuild msd-vgg.onnx from the authors' MSD_vgg TensorFlow checkpoint.

Only needed to regenerate the embedded classifier. An app build uses the
included ONNX file directly, without Python, TensorFlow, or Internet access.
Usage on a copy of the source tree (NumPy and onnx 1.21):
    python convert_msd_vgg.py PATH_TO_MSD_vgg/.data-00000-of-00001

Source repository and ISC permission notice are in ../../NOTICE.md. The
input is the weight shard from musicnn/MSD_vgg at commit
516acb2a0ff5ef73f64547898e018e793152c506. Byte ranges below are the entries
of that revision's .index. No optimizer state or training samples are used.
"""
from hashlib import sha256
from pathlib import Path
import sys

import numpy as np
import onnx
from onnx import TensorProto as T, helper as h, numpy_helper as nh

weights = Path(sys.argv[1]).read_bytes()
expected = "9683d756b8311146534f333502ebf4a2a78a3e320c54ab0411dff6186d8375fc"
if sha256(weights).hexdigest() != expected:
    raise ValueError("MSD_vgg checkpoint revision mismatch")

params, layers = [], []


def tensor(name, offset, shape, perm=None):
    values = np.frombuffer(weights, dtype="<f4", offset=offset, count=int(np.prod(shape))).reshape(shape)
    if perm:
        values = values.transpose(perm)
    if not np.all(np.isfinite(values)):
        raise ValueError(name)
    params.append(nh.from_array(np.ascontiguousarray(values), name))
    return name


def op(kind, inputs, name, **attrs):
    layers.append(h.make_node(kind, inputs, [name], name=name, **attrs))
    return name


def normalize(x, n):
    # gamma, beta, running mean and variance from the inference variables.
    count = 128 if n else 1
    base = 7099424 + (n - 1) * 4096 if n else 7099392
    v = [tensor(f"bn{n}_{i}", base + j * count * 4, [count])
         for i, j in enumerate((3, 0, 6, 7))]
    return op("BatchNormalization", [x, *v], f"norm{n}", epsilon=0.001)


x = normalize("mel", 0)
for i, offset in enumerate([0, 15360, 1786368, 3557376, 5328384], 1):
    k = tensor(f"w{i}", offset + 1536, [3, 3, 1 if i == 1 else 128, 128], [3, 2, 0, 1])
    b = tensor(f"b{i}", offset, [128])
    x = op("Conv", [x, k, b], f"conv{i}", pads=[1] * 4, kernel_shape=[3, 3])
    x = normalize(op("Relu", [x], f"act{i}"), i)
    stride = 4 if i == 5 else 2
    x = op("MaxPool", [x], f"pool{i}", strides=[stride] * 2,
           kernel_shape=[4, 1] if i == 1 else [stride] * 2)

# The training network flattened time/frequency first, channels last.
x = op("Transpose", [x], "nhwc", perm=[0, 2, 3, 1])
x = op("Flatten", [x], "embedding", axis=1)
x = op("Gemm", [x, tensor("dense", 7120512, [256, 50]),
                tensor("bias", 7119912, [50])], "logits")
op("Sigmoid", [x], "scores")
graph = h.make_graph(layers, "MSD_vgg",
                     [h.make_tensor_value_info("mel", T.FLOAT, [1, 1, 187, 96])],
                     [h.make_tensor_value_info("scores", T.FLOAT, [1, 50])], params)
model = h.make_model(graph, producer_name="Forma HiFi", ir_version=7,
                     opset_imports=[h.make_opsetid("", 11)])
model.doc_string = "MSD_vgg, Music Technology Group UPF, Jordi Pons 2019. See musicnn-ISC.txt."
onnx.checker.check_model(model, full_check=True)
output = Path(__file__).with_name("msd-vgg.onnx")
onnx.save(model, output)
print(sha256(output.read_bytes()).hexdigest(), output.name, output.stat().st_size)
